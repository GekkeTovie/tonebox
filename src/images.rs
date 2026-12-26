//! Cover art: fetched on worker threads from Spotify's image CDN (the same
//! addresses the client uses), cached on disk, uploaded as egui textures.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};

pub enum Slot {
    Loading,
    /// The cover, its average colour, a tiny blurred copy for a soft backdrop, and the three
    /// colours it is made of.
    Ready(TextureHandle, Color32, TextureHandle, [Color32; 3], Box<[u8;512]>),
    Failed,
}

/// Covers kept as textures even when they're off screen. On Windows each held cover costs about
/// 0.6 MB of committed driver memory; 120 holds the mosaic cards on Home plus several screens of
/// art, while a cover let go comes back from the disk cache when shown again.
const KEEP_COVERS: usize = 120;

pub struct Images {
    slots: HashMap<String, Slot>,
    /// When each cover was last drawn.
    used: HashMap<String, Instant>,
    req: Sender<String>,
    done: Receiver<(String, Option<(ColorImage, Color32, ColorImage, [Color32; 3])>)>,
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

/// The three colours a cover is made of, strongest first, for the moving backdrop of the full
/// screen. Buckets keep near shades together, so one colour does not take all three places.
pub fn palette_of(img: &image::RgbaImage) -> [Color32; 3] {
    let small = image::imageops::thumbnail(img, 32, 32);
    // (bucket, pixels, summed red, green, blue)
    let mut seen: std::collections::HashMap<[u8; 3], (u32, u32, u32, u32)> = std::collections::HashMap::new();
    for p in small.pixels() {
        if p[3] < 32 {
            continue;
        }
        let b = [p[0] / 48, p[1] / 48, p[2] / 48];
        let e = seen.entry(b).or_insert((0, 0, 0, 0));
        e.0 += 1;
        e.1 += p[0] as u32;
        e.2 += p[1] as u32;
        e.3 += p[2] as u32;
    }
    let mut list: Vec<([u8; 3], u32, u32, u32, u32)> = seen.into_iter().map(|(b, (n, r, g, bl))| (b, n, r, g, bl)).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1));
    let mut out: Vec<Color32> = Vec::new();
    for (_, n, r, g, b) in list {
        let n = n.max(1);
        let c = Color32::from_rgb((r / n) as u8, (g / n) as u8, (b / n) as u8);
        // Two buckets that look the same cost a place and give no second colour.
        if out.iter().any(|o| {
            let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
            d(o.r(), c.r()) + d(o.g(), c.g()) + d(o.b(), c.b()) < 60
        }) {
            continue;
        }
        out.push(c);
        if out.len() == 3 {
            break;
        }
    }
    while out.len() < 3 {
        let fill = out.first().copied().unwrap_or(Color32::from_rgb(90, 90, 110));
        out.push(fill);
    }
    [out[0], out[1], out[2]]
}

fn decode(bytes: &[u8]) -> Option<(ColorImage, Color32, ColorImage, [Color32; 3])> {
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
    let palette = palette_of(&img);
    Some((cover, avg, blur, palette))
}

fn cover_samples(img:&ColorImage)->Box<[u8;512]> {
    let mut out=Box::new([0;512]); let [w,h]=img.resolution();
    if w==0 || h==0 {return out}
    for y in 0..16 { for x in 0..32 {
        let c=img[(((2*x+1)*w/64).min(w-1),((2*y+1)*h/32).min(h-1))];
        out[y*32+x]=((54*c.r() as u16+183*c.g() as u16+19*c.b() as u16)/256)as u8;
    }}
    out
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
        Images { slots: HashMap::new(), used: HashMap::new(), req, done }
    }

    pub fn pump(&mut self, ctx: &egui::Context) {
        let mut added = false;
        while let Ok((url, out)) = self.done.try_recv() {
            let ready = out.is_some();
            let slot = match out {
                Some((img, avg, blur, palette)) => { let luma=cover_samples(&img); Slot::Ready(
                    ctx.load_texture(&url, img, TextureOptions::LINEAR),
                    avg,
                    ctx.load_texture(format!("{url}#blur"), blur, TextureOptions::LINEAR),
                    palette, luma,
                )},
                None => Slot::Failed,
            };
            if ready {
                self.used.entry(url.clone()).or_insert_with(Instant::now);
                added = true;
            }
            self.slots.insert(url, slot);
        }
        if added {
            self.sweep();
        }
    }

    /// Lets go of the least recently drawn covers down to KEEP_COVERS, so a burst of new pages
    /// cannot hold hundreds of textures at once. A cover let go comes back from the disk cache.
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
            Some(Slot::Ready(t, c, _, _, _)) => {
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

    /// Ask for every piece of a cover and say whether all pieces are ready to draw.
    pub fn prepare(&mut self, url: &str) -> bool {
        let mut ready = true;
        for u in url.split('|').filter(|s| !s.is_empty()) {
            if self.get(u).is_none() {
                ready = false;
            }
        }
        ready
    }

    /// The tiny blurred copy of a cover, for the lyrics backdrop. Asks for the cover when it is
    /// new, so the wash arrives with the picture.
    pub fn blurred(&mut self, url: &str) -> Option<egui::TextureId> {
        if url.is_empty() {
            return None;
        }
        let _ = self.get(url);
        match self.slots.get(url) {
            Some(Slot::Ready(_, _, b, _, _)) => Some(b.id()),
            _ => None,
        }
    }

    /// The three colours of a cover, for the moving backdrop of the full screen. Asks for the cover
    /// when it is new, so the colours arrive with the picture and follow a new song by themselves.
    pub fn cached_tint(&self, url:&str)->Option<[Color32;3]> {match self.slots.get(url){Some(Slot::Ready(_,_,_,palette,_))=>Some(*palette),_=>None}}
    pub fn tint(&mut self, url: &str) -> Option<[Color32; 3]> {
        if url.is_empty() {
            return None;
        }
        let _ = self.get(url);
        match self.slots.get(url) {
            Some(Slot::Ready(_, _, _, p, _)) => Some(*p),
            _ => None,
        }
    }

    /// A tiny luminance thumbnail from the existing decoded cover. No duplicate download or disk cache.
    pub fn ascii_samples(&mut self, url:&str)->Option<[u8;512]> {
        self.get(url)?;
        match self.slots.get(url)? {Slot::Ready(_,_,_,_,luma)=>Some(**luma),_=>None}
    }

    pub fn pending(&self) -> usize {
        self.slots.values().filter(|s| matches!(s, Slot::Loading)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(blocks: &[(u8, u8, u8, u32)]) -> image::RgbaImage {
        // The blocks are laid out in vertical stripes: fill each width with one colour.
        let total: u32 = blocks.iter().map(|b| b.3).sum();
        let mut out = image::RgbaImage::new(total.max(1), 8);
        let mut x = 0;
        for (r, g, b, w) in blocks {
            for i in 0..*w {
                for y in 0..8 {
                    out.put_pixel(x + i, y, image::Rgba([*r, *g, *b, 255]));
                }
            }
            x += *w;
        }
        out
    }

    /// The three colours of a cover come out strongest first, and a cover with one strong colour
    /// and a small accent still gives its accent a place.
    #[test]
    fn a_cover_gives_its_three_colours() {
        let p = palette_of(&img(&[(20, 90, 40, 60), (220, 30, 30, 20), (30, 60, 210, 20)]));
        assert!(p[0].g() > p[0].r() && p[0].g() > p[0].b(), "the largest part is the green: {:?}", p[0]);
        let has_red = p.iter().any(|c| c.r() > 150 && c.g() < 90);
        let has_blue = p.iter().any(|c| c.b() > 140 && c.r() < 110);
        assert!(has_red, "the red piece gets a colour: {p:?}");
        assert!(has_blue, "the blue piece gets a colour: {p:?}");
    }

    /// A cover of one colour still fills three places, so the backdrop always has three washes.
    #[test]
    fn a_cover_of_one_colour_still_gives_three() {
        let p = palette_of(&img(&[(120, 40, 160, 40)]));
        assert_eq!(p[0], p[1]);
        assert_eq!(p[1], p[2]);
        assert!(p[0].r() > 80 && p[0].b() > 120, "the colour is the cover's: {:?}", p[0]);
    }
}

#[cfg(test)]
impl Images {
    /// An original synthetic cover for native renderer tests. No network, disk caches or logged-in data.
    pub(crate) fn fixture_loading(&mut self, name:&str) {
        self.slots.insert(name.into(), Slot::Loading);
    }

    pub(crate) fn fixture_cover(&mut self, ctx:&egui::Context, name:&str) {
        let n=96usize;let mut data=Vec::with_capacity(n*n);
        for y in 0..n {for x in 0..n{
            let u=x as f32/n as f32;let v=y as f32/n as f32;
            let moon=((u-0.64).powi(2)+(v-0.3).powi(2)).sqrt();
            let ridge=0.56+0.12*(u*11.).sin()-0.05*u;
            let c=if moon<0.145 {Color32::from_rgb(255,215,154)}
              else if v>ridge {let a=(v-ridge)*100.;Color32::from_rgb((31.+a) as u8,(35.+a) as u8,(70.+a) as u8)}
              else{Color32::from_rgb((38.+146.*v) as u8,(36.+53.*v) as u8,(98.+59.*u) as u8)};
            data.push(c);
        }}
        let im=ColorImage::new([n,n],data);let luma=cover_samples(&im);let avg=Color32::from_rgb(109,86,125);
        let t=ctx.load_texture("offline-fixture-cover",im,TextureOptions::LINEAR);
        self.slots.insert(name.into(),Slot::Ready(t.clone(),avg,t,[avg,Color32::from_rgb(255,215,154),Color32::from_rgb(31,35,70)],luma));
    }
}
