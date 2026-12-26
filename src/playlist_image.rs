//! Prepares a chosen image for Spotify's playlist cover upload and picks the file.
//!
//! The upload goes through Spotify's own `PlaylistAPI`, the same path as its playlist edit
//! dialog: a 640 x 640 centre-cropped JPEG first goes to Spotify's image service, and the
//! returned token is registered on the playlist.

use base64::Engine as _;
use image::{DynamicImage, imageops::FilterType};
use std::path::PathBuf;

/// Spotify's square playlist cover; 640 px matches its largest standard cover size.
const COVER_SIZE: u32 = 640;
/// Keep the JPEG under the 256 KB limit Spotify's public playlist image API uses.
const MAX_UPLOAD_BYTES: usize = 256 * 1024;
/// Larger files are refused before they are read into memory.
pub const MAX_INPUT_BYTES: u64 = 25 * 1024 * 1024;
/// Quality steps: start high, lower it only when the JPEG would be too large.
const QUALITIES: [u8; 6] = [88, 78, 68, 58, 48, 36];

/// Crop the image to a centred square, scale it to 640 x 640 and encode it as JPEG.
pub fn prepare(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.is_empty() {
        return Err("the file is empty".into());
    }
    let img = image::load_from_memory(bytes).map_err(|_| "choose a JPEG or PNG image".to_string())?;
    let (w, h) = (img.width(), img.height());
    if w < 200 || h < 200 {
        return Err("choose an image of at least 200 x 200 pixels".into());
    }
    if w > 12_000 || h > 12_000 {
        return Err("this image is too large to use as a cover".into());
    }
    let square = centre_square(img);
    let rgb = square.to_rgb8();
    let mut out = Vec::new();
    for quality in QUALITIES {
        out.clear();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        encoder.encode_image(&rgb).map_err(|_| "could not convert this image".to_string())?;
        if out.len() <= MAX_UPLOAD_BYTES {
            return Ok(out);
        }
    }
    Err("could not make this image small enough for Spotify".into())
}

fn centre_square(img: DynamicImage) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    let side = w.min(h);
    let cropped = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    if side == COVER_SIZE {
        cropped
    } else {
        cropped.resize_exact(COVER_SIZE, COVER_SIZE, FilterType::Lanczos3)
    }
}

/// The JSON argument for the bridge's `uploadPlaylistImage` command.
pub fn upload_arg(uri: &str, jpeg: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "uri": uri,
        "image": base64::engine::general_purpose::STANDARD.encode(jpeg),
    })
}

/// Open the system image picker. Returns None when the person cancels.
#[cfg(target_os = "windows")]
pub fn pick_image(owner: isize) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
        OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };

    let filter: Vec<u16> = "Images (*.jpg;*.jpeg;*.png)\0*.jpg;*.jpeg;*.png\0All files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Choose a playlist image\0".encode_utf16().collect();
    let mut file = vec![0u16; 1024];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as *mut core::ffi::c_void;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_HIDEREADONLY;
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(0);
    (len > 0).then(|| PathBuf::from(OsString::from_wide(&file[..len])))
}

/// Linux fallback: ask the desktop's file dialog through zenity or kdialog.
#[cfg(not(target_os = "windows"))]
pub fn pick_image(_owner: isize) -> Option<PathBuf> {
    use std::process::Command;
    let pick = |command: &str, args: &[&str]| -> Option<PathBuf> {
        let out = Command::new(command).args(args).output().ok()?;
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (out.status.success() && !path.is_empty()).then(|| PathBuf::from(path))
    };
    pick("zenity", &["--file-selection", "--title=Choose a playlist image", "--file-filter=Images | *.png *.jpg *.jpeg"])
        .or_else(|| pick("kdialog", &["--title", "Choose a playlist image", "--getopenfilename", ".", "Images (*.png *.jpg *.jpeg)"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([(x * 3) as u8, (y * 5) as u8, ((x + y) * 7) as u8])
        });
        let mut bytes = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .expect("encode fixture");
        bytes
    }

    #[test]
    fn a_wide_image_is_centre_cropped_and_scaled_to_a_square_jpeg() {
        let jpeg = prepare(&png_of(800, 400)).expect("prepared");
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "JPEG start marker");
        assert!(jpeg.len() <= MAX_UPLOAD_BYTES);
        let out = image::load_from_memory(&jpeg).expect("decode result");
        assert_eq!((out.width(), out.height()), (COVER_SIZE, COVER_SIZE));
    }

    #[test]
    fn empty_tiny_and_non_image_files_are_refused() {
        assert!(prepare(&[]).is_err());
        assert!(prepare(&png_of(100, 100)).is_err());
        assert!(prepare(b"not an image").is_err());
    }

    #[test]
    fn the_upload_argument_carries_the_uri_and_base64_jpeg() {
        let jpeg = [0xFF, 0xD8, 0xFF, 0xD9];
        let arg = upload_arg("spotify:playlist:mine", &jpeg);
        assert_eq!(arg["uri"], "spotify:playlist:mine");
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(arg["image"].as_str().expect("base64 string"))
            .expect("valid base64");
        assert_eq!(decoded, jpeg);
    }
}
