//! Fallback fonts for characters Tonebox's main font doesn't have (Japanese, Chinese, Korean,
//! Thai, Indian scripts, symbols...), so titles never show empty squares.
//!
//! Those Windows fonts are large (Yu Gothic 14 MB, Microsoft YaHei 20 MB), so none is loaded up
//! front: when text with new characters arrives, a background thread checks which characters the
//! fonts in use lack, finds the first Windows font that has them, and only that one is added.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use skrifa::{FontRef, MetadataProvider};

/// A font file's bytes. On Windows the file is mapped, not copied: its pages are shared with every
/// other program using that font and only the parts actually read take RAM (Yu Gothic alone was
/// 14 MB of Tonebox's own memory when read into a buffer).
pub struct FontFile {
    #[cfg(target_os = "windows")]
    view: *const u8,
    #[cfg(target_os = "windows")]
    len: usize,
    #[cfg(not(target_os = "windows"))]
    data: Vec<u8>,
}

// The mapping is read-only and lives until dropped.
unsafe impl Send for FontFile {}
unsafe impl Sync for FontFile {}

#[cfg(target_os = "windows")]
mod map {
    use std::ffi::c_void;
    unsafe extern "system" {
        pub fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *mut c_void, disp: u32, flags: u32, tmpl: *mut c_void) -> *mut c_void;
        pub fn CreateFileMappingW(file: *mut c_void, sa: *mut c_void, protect: u32, hi: u32, lo: u32, name: *const u16) -> *mut c_void;
        pub fn MapViewOfFile(map: *mut c_void, access: u32, hi: u32, lo: u32, len: usize) -> *mut c_void;
        pub fn UnmapViewOfFile(base: *const c_void) -> i32;
        pub fn GetFileSizeEx(file: *mut c_void, size: *mut i64) -> i32;
        pub fn CloseHandle(h: *mut c_void) -> i32;
    }
}

impl FontFile {
    pub fn open(path: &std::path::Path) -> Option<FontFile> {
        #[cfg(target_os = "windows")]
        unsafe {
            use std::os::windows::ffi::OsStrExt;
            let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            // GENERIC_READ, share read/delete, OPEN_EXISTING.
            let f = map::CreateFileW(name.as_ptr(), 0x8000_0000, 0x1 | 0x4, std::ptr::null_mut(), 3, 0, std::ptr::null_mut());
            if f as isize == -1 {
                return None;
            }
            let mut size = 0i64;
            let ok = map::GetFileSizeEx(f, &mut size) != 0 && size > 0;
            // PAGE_READONLY; FILE_MAP_READ.
            let m = if ok { map::CreateFileMappingW(f, std::ptr::null_mut(), 0x02, 0, 0, std::ptr::null()) } else { std::ptr::null_mut() };
            map::CloseHandle(f);
            if m.is_null() {
                return None;
            }
            let view = map::MapViewOfFile(m, 0x0004, 0, 0, 0);
            map::CloseHandle(m);
            if view.is_null() {
                return None;
            }
            Some(FontFile { view: view as *const u8, len: size as usize })
        }
        #[cfg(not(target_os = "windows"))]
        {
            std::fs::read(path).ok().map(|data| FontFile { data })
        }
    }

    pub fn bytes(&self) -> &[u8] {
        #[cfg(target_os = "windows")]
        unsafe {
            std::slice::from_raw_parts(self.view, self.len)
        }
        #[cfg(not(target_os = "windows"))]
        {
            &self.data
        }
    }
}

impl Drop for FontFile {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        unsafe {
            map::UnmapViewOfFile(self.view as *const std::ffi::c_void);
        }
    }
}

/// A font file for egui, opened once for the whole run (egui keeps fonts for as long as they are
/// in use and the theme may be applied again many times).
pub fn shared_font(path: &std::path::Path) -> Option<&'static [u8]> {
    static OPEN: Mutex<Vec<(PathBuf, &'static FontFile)>> = Mutex::new(Vec::new());
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, f)) = open.iter().find(|(p, _)| p == path) {
        return Some(f.bytes());
    }
    let f: &'static FontFile = Box::leak(Box::new(FontFile::open(path)?));
    open.push((path.to_path_buf(), f));
    Some(f.bytes())
}

/// On Windows `seguiemj.ttf` (Segoe UI Emoji) comes first so emoji get their colour glyphs, not
/// the monochrome outlines in Segoe UI Symbol.
#[cfg(target_os = "windows")]
const CANDIDATES: &[(&str, u32)] = &[
    ("seguiemj.ttf", 0),
    ("seguisym.ttf", 0),
    ("YuGothM.ttc", 0),
    ("msyh.ttc", 0),
    ("msjh.ttc", 0),
    ("malgun.ttf", 0),
    ("LeelawUI.ttf", 0),
    ("Nirmala.ttc", 0),
    ("Nirmala.ttf", 0),
    ("ebrima.ttf", 0),
    ("gadugi.ttf", 0),
    ("mmrtext.ttf", 0),
    ("himalaya.ttf", 0),
    ("javatext.ttf", 0),
    ("mvboli.ttf", 0),
    ("taile.ttf", 0),
    ("ntailu.ttf", 0),
    ("phagspa.ttf", 0),
    ("monbaiti.ttf", 0),
    ("simsun.ttc", 0),
    ("SimsunExtG.ttf", 0),
];

/// On Linux the font packages put their files anywhere under the font folders, and their names
/// differ per distribution, so the files are looked up by name in whatever is installed.
#[cfg(not(target_os = "windows"))]
const CANDIDATES: &[(&str, u32)] = &[
    ("NotoColorEmoji.ttf", 0),
    ("Noto-COLRv1.ttf", 0),
    ("NotoEmoji-Regular.ttf", 0),
    ("NotoSansSymbols2-Regular.ttf", 0),
    ("Symbola.ttf", 0),
    ("NotoSansCJK-Regular.ttc", 0),
    ("NotoSansSC-Regular.otf", 0),
    ("NotoSansJP-Regular.otf", 0),
    ("NotoSansKR-Regular.otf", 0),
    ("NotoSansThai-Regular.ttf", 0),
    ("NotoSansDevanagari-Regular.ttf", 0),
    ("NotoSansArabic-Regular.ttf", 0),
    ("DejaVuSans.ttf", 0),
];

#[cfg(target_os = "windows")]
fn font_dirs() -> Vec<PathBuf> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    vec![PathBuf::from(windir).join("Fonts"), dirs::data_local_dir().unwrap_or_default().join(r"Microsoft\Windows\Fonts")]
}

#[cfg(target_os = "windows")]
fn find(file: &str) -> Option<PathBuf> {
    font_dirs().into_iter().map(|d| d.join(file)).find(|p| p.exists())
}

/// Every font file under the system's font folders, read once.
#[cfg(not(target_os = "windows"))]
fn find(file: &str) -> Option<PathBuf> {
    static INDEX: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    let files = INDEX.get_or_init(|| {
        let mut roots = vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")];
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            roots.push(home.join(".local/share/fonts"));
            roots.push(home.join(".fonts"));
        }
        let mut out = vec![];
        for r in roots {
            walk_fonts(&r, 0, &mut out);
        }
        out
    });
    files.iter().find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(file))).cloned()
}

#[cfg(not(target_os = "windows"))]
fn walk_fonts(dir: &std::path::Path, depth: u32, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entry) = std::fs::read_dir(dir) else { return };
    for e in entry.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk_fonts(&p, depth + 1, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf") || x.eq_ignore_ascii_case("ttc")) {
            out.push(p);
        }
    }
}

/// Characters that never need a glyph (controls, joiners, variation selectors, tags).
fn invisible(c: char) -> bool {
    let u = c as u32;
    c.is_control() || (0x200B..=0x200F).contains(&u) || (0x2028..=0x202E).contains(&u) || (0x2060..=0x206F).contains(&u) || (0xFE00..=0xFE0F).contains(&u) || u == 0xFEFF || u >= 0xE0000
}

/// Which of `chars` this font file has.
fn covered(path: &PathBuf, index: u32, chars: &[char]) -> Vec<char> {
    let Some(file) = FontFile::open(path) else { return vec![] };
    let Ok(font) = FontRef::from_index(file.bytes(), index) else { return vec![] };
    let map = font.charmap();
    chars.iter().copied().filter(|c| map.map(*c).is_some()).collect()
}

/// A fallback font Tonebox added: (file, face).
pub type Extra = (PathBuf, u32);

#[derive(Default)]
pub struct Fallbacks {
    /// Characters already looked at.
    seen: HashSet<char>,
    /// Characters waiting to be looked at.
    queue: Vec<char>,
    /// Fonts in use: the theme's font, then the fallbacks added so far.
    pub extras: Vec<Extra>,
    /// A search running in the background, and its answer.
    busy: Option<Arc<Mutex<Option<Vec<Extra>>>>>,
}

impl Fallbacks {
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }


    /// Notes text that will be shown; only characters outside plain ASCII are looked at.
    pub fn see(&mut self, s: &str) {
        for c in s.chars() {
            if !c.is_ascii() && !invisible(c) && self.seen.insert(c) {
                self.queue.push(c);
            }
        }
    }

    /// Starts a background search for new characters, and returns true once the fonts in use
    /// changed (the caller then rebuilds its fonts with `extras`).
    pub fn poll(&mut self, base_font: Option<PathBuf>) -> bool {
        if let Some(slot) = &self.busy {
            let done = slot.lock().ok().and_then(|mut s| s.take());
            let Some(found) = done else { return false };
            self.busy = None;
            let before = self.extras.len();
            for f in found {
                if !self.extras.contains(&f) {
                    self.extras.push(f);
                }
            }
            return self.extras.len() != before;
        }
        if self.queue.is_empty() {
            return false;
        }
        let chars = std::mem::take(&mut self.queue);
        let in_use: Vec<Extra> = base_font.into_iter().map(|p| (p, 0)).chain(self.extras.iter().cloned()).collect();
        let slot = Arc::new(Mutex::new(None));
        self.busy = Some(slot.clone());
        std::thread::Builder::new()
            .name("glyph-fallback".into())
            .spawn(move || {
                let mut missing = chars;
                for (p, i) in &in_use {
                    let have = covered(p, *i, &missing);
                    missing.retain(|c| !have.contains(c));
                }
                let mut add = vec![];
                for (file, index) in CANDIDATES {
                    if missing.is_empty() {
                        break;
                    }
                    let Some(p) = find(file) else { continue };
                    if in_use.iter().any(|(q, _)| *q == p) {
                        continue;
                    }
                    let have = covered(&p, *index, &missing);
                    if !have.is_empty() {
                        missing.retain(|c| !have.contains(c));
                        add.push((p, *index));
                    }
                }
                if let Ok(mut s) = slot.lock() {
                    *s = Some(add);
                }
            })
            .ok();
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "windows")]
    fn finds_fonts_for_japanese_and_korean() {
        let mut f = Fallbacks::default();
        f.see("大谷智哉 · ひらがな · 한국어 · ★");
        let base = find("segoeui.ttf");
        assert!(!f.poll(base.clone()));
        let t0 = std::time::Instant::now();
        while !f.poll(base.clone()) {
            assert!(t0.elapsed().as_secs() < 30, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let names: Vec<String> = f.extras.iter().map(|(p, _)| p.file_name().unwrap().to_string_lossy().to_lowercase()).collect();
        assert!(names.iter().any(|n| n.starts_with("yugoth")), "{names:?}");
        assert!(names.iter().any(|n| n == "malgun.ttf"), "{names:?}");
        // Nothing new to look at: no more work.
        f.see("大谷");
        assert!(!f.poll(base));
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn finds_the_symbol_font_for_a_music_note() {
        let mut f = Fallbacks::default();
        f.see("♪");
        let base = find("segoeui.ttf");
        assert!(!f.poll(base.clone()));
        let t0 = std::time::Instant::now();
        while !f.poll(base.clone()) {
            assert!(t0.elapsed().as_secs() < 30, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let names: Vec<String> = f.extras.iter().map(|(p, _)| p.file_name().unwrap().to_string_lossy().to_lowercase()).collect();
        assert!(names.iter().any(|n| n == "seguisym.ttf"), "{names:?}");
        assert!(!names.iter().any(|n| n == "seguiemj.ttf"), "the note went to the colour emoji font: {names:?}");
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn finds_the_colour_emoji_font_for_emoji() {
        let mut f = Fallbacks::default();
        f.see("👻🔥💜🫠");
        let base = find("segoeui.ttf");
        assert!(!f.poll(base.clone()));
        let t0 = std::time::Instant::now();
        while !f.poll(base.clone()) {
            assert!(t0.elapsed().as_secs() < 30, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let names: Vec<String> = f.extras.iter().map(|(p, _)| p.file_name().unwrap().to_string_lossy().to_lowercase()).collect();
        assert!(names.iter().any(|n| n == "seguiemj.ttf"), "{names:?}");
        assert!(!names.iter().any(|n| n == "seguisym.ttf"), "emoji went to the monochrome symbol font: {names:?}");
    }

    /// Linux has whatever its font packages installed: the test asks for a symbol and says what it
    /// found, skipping only on a system with no fallback font at all.
    #[test]
    #[cfg(not(target_os = "windows"))]
    fn finds_a_fallback_font_for_a_symbol() {
        if find("DejaVuSans.ttf").is_none() && find("NotoSansSymbols2-Regular.ttf").is_none() {
            eprintln!("no fallback font installed here; nothing to look for");
            return;
        }
        let mut f = Fallbacks::default();
        f.see("★ ☃");
        assert!(!f.poll(None));
        let t0 = std::time::Instant::now();
        while !f.poll(None) {
            assert!(t0.elapsed().as_secs() < 30, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!f.extras.is_empty(), "no fallback font was added");
    }
}
