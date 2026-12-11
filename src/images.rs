//! Cover art: fetched on worker threads from Spotify's image CDN (the same
//! addresses the client uses), cached on disk, uploaded as egui textures.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};

pub enum Slot {
    Loading,
    /// The cover, its average colour, and a tiny blurred copy for a soft backdrop.
    Ready(TextureHandle, Color32, TextureHandle),
    Failed,
}

/// Covers kept as textures even when they're off screen (a long list scrolled through once used
/// to keep every cover it showed, about 400 KB each).
const KEEP_COVERS: usize = 120;
/// A cover not drawn for this long may be let go once more than KEEP_COVERS are held; it comes
/// back from the disk cache when shown again.
const UNUSED_FOR: Duration = Duration::from_secs(60);
/// How often the cover cache is looked over.
const SWEEP_EVERY: Duration = Duration::from_secs(15);

pub struct Images {
    slots: HashMap<String, Slot>,
    /// When each cover was last drawn.
    used: HashMap<String, Instant>,
    last_sweep: Instant,
    req: Sender<String>,
    done: Receiver<(String, Option<(ColorImage, Color32, ColorImage)>)>,
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("tonebox").join("covers")
}

fn key(url: &str) -> String {
    // FNV-1a, enough to name cache files.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    let path = cache_dir().join(key(url));
    if let Ok(b) = std::fs::read(&path) {
        return Some(b);
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return std::fs::read(url).ok();
    }
    let bytes = ureq::get(url).call().ok()?.body_mut().with_config().limit(16 * 1024 * 1024).read_to_vec().ok()?;
    let _ = std::fs::create_dir_all(cache_dir());
    let _ = std::fs::write(&path, &bytes);
    Some(bytes)
}

/// The blurred copy is 24 px wide: stretched over a page it is a wash of colour, not a picture,
/// and it costs almost nothing to keep next to the cover.
const BLUR_PX: u32 = 24;

fn decode(bytes: &[u8]) -> Option<(ColorImage, Color32, ColorImage)> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let img = if img.width() > 320 { image::imageops::thumbnail(&img, 320, 320 * img.height() / img.width().max(1)) } else { img };
    // Average colour, for the gradient behind page headers.
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for p in img.pixels().step_by(7) {
        r += p[0] as u64;
        g += p[1] as u64;
        b += p[2] as u64;
        n += 1;
    }
    let n = n.max(1);
    let avg = Color32::from_rgb((r / n) as u8, (g / n) as u8, (b / n) as u8);
    let size = [img.width() as usize, img.height() as usize];
    let cover = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    // Blur first, then shrink: the other way round keeps the hard edges of the small copy.
    let soft = image::imageops::blur(&img, 9.0);
    let small = image::imageops::thumbnail(&soft, BLUR_PX, BLUR_PX);
    let blur = ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw());
    Some((cover, avg, blur))
}

impl Images {
    pub fn new(ctx: egui::Context) -> Images {
        let (req, req_rx) = channel::<String>();
        let (done_tx, done) = channel();
        let req_rx = Arc::new(Mutex::new(req_rx));
        for i in 0..4 {
            let rx = req_rx.clone();
            let tx = done_tx.clone();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name(format!("covers-{i}"))
                .spawn(move || {
                    loop {
                        let url = match rx.lock().unwrap().recv() {
                            Ok(u) => u,
                            Err(_) => return,
                        };
                        let out = fetch(&url).and_then(|b| decode(&b));
                        let _ = tx.send((url, out));
                        ctx.request_repaint();
                    }
                })
                .ok();
        }
        Images { slots: HashMap::new(), used: HashMap::new(), last_sweep: Instant::now(), req, done }
    }

    pub fn pump(&mut self, ctx: &egui::Context) {
        while let Ok((url, out)) = self.done.try_recv() {
            let slot = match out {
                Some((img, avg, blur)) => Slot::Ready(
                    ctx.load_texture(&url, img, TextureOptions::LINEAR),
                    avg,
                    ctx.load_texture(format!("{url}#blur"), blur, TextureOptions::LINEAR),
                ),
                None => Slot::Failed,
            };
            self.slots.insert(url, slot);
        }
        if self.last_sweep.elapsed() >= SWEEP_EVERY {
            self.last_sweep = Instant::now();
            self.sweep();
        }
    }

    /// Lets go of the covers that haven't been drawn for a while, oldest first, down to KEEP_COVERS.
    fn sweep(&mut self) {
        let ready = self.slots.values().filter(|s| matches!(s, Slot::Ready(..))).count();
        if ready <= KEEP_COVERS {
            return;
        }
        let mut old: Vec<(Instant, String)> = self
            .slots
            .iter()
            .filter(|(_, s)| matches!(s, Slot::Ready(..)))
            .filter_map(|(u, _)| self.used.get(u).map(|t| (*t, u.clone())))
            .filter(|(t, _)| t.elapsed() >= UNUSED_FOR)
            .collect();
        old.sort();
        for (_, url) in old.into_iter().take(ready - KEEP_COVERS) {
            self.slots.remove(&url);
            self.used.remove(&url);
        }
    }

    /// The texture for a URL, asking for it the first time.
    pub fn get(&mut self, url: &str) -> Option<(egui::TextureId, Color32)> {
        if url.is_empty() {
            return None;
        }
        match self.slots.get(url) {
            Some(Slot::Ready(t, c, _)) => {
                let (id, c) = (t.id(), *c);
                match self.used.get_mut(url) {
                    Some(at) => *at = Instant::now(),
                    None => {
                        self.used.insert(url.to_string(), Instant::now());
                    }
                }
                Some((id, c))
            }
            Some(_) => None,
            None => {
                self.slots.insert(url.to_string(), Slot::Loading);
                let _ = self.req.send(url.to_string());
                None
            }
        }
    }

    /// The tiny blurred copy of a cover, for the lyrics backdrop. Asks for the cover when it is
    /// new, so the wash arrives with the picture.
    pub fn blurred(&mut self, url: &str) -> Option<egui::TextureId> {
        if url.is_empty() {
            return None;
        }
        let _ = self.get(url);
        match self.slots.get(url) {
            Some(Slot::Ready(_, _, b)) => Some(b.id()),
            _ => None,
        }
    }

    pub fn pending(&self) -> usize {
        self.slots.values().filter(|s| matches!(s, Slot::Loading)).count()
    }
}
