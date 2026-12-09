//! Puts Tonebox's logo into the program file, so Explorer, the taskbar and Task Manager show it.
//!
//! The icon (assets/tonebox.ico, the person's own logo) is turned into a Windows resource file
//! (.res) here, by hand, and handed to the linker: no resource compiler needs to be installed.
//! It also saves the 256-pixel picture from the icon for the window icon and the start-up screen.
//! The installer (installer/) reuses `build` for its own icon.

use std::path::{Path, PathBuf};

#[allow(dead_code)]
fn main() {
    build(Path::new("."), "Tonebox", "tonebox.exe", env!("CARGO_PKG_VERSION"), None);
}

/// Builds the icon and details resource for a program made from this folder (`root`): Tonebox
/// itself, or its installer (installer/build.rs uses this too, with its own name).
/// `manifest` (application manifest XML) is embedded when given.
pub fn build(root: &Path, product: &str, file_name: &str, version: &str, manifest: Option<&str>) {
    let ico_path = root.join("assets").join("tonebox.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());
    let ico = std::fs::read(&ico_path).expect("assets/tonebox.ico");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;

    // The images inside the icon: (width, height, colours, planes, bits, bytes).
    let mut entries = vec![];
    for i in 0..count {
        let e = &ico[6 + 16 * i..6 + 16 * (i + 1)];
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let offset = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        entries.push((e[0], e[1], e[2], u16::from_le_bytes([e[4], e[5]]), u16::from_le_bytes([e[6], e[7]]), &ico[offset..offset + size]));
    }

    // The biggest picture (256 px, stored as PNG) for the window icon and the splash.
    let big = entries
        .iter()
        .filter(|e| e.5.starts_with(b"\x89PNG"))
        .max_by_key(|e| if e.0 == 0 { 256 } else { e.0 as u32 })
        .map(|e| e.5.to_vec())
        .unwrap_or_else(|| std::fs::read(root.join("assets").join("tonebox-512.png")).unwrap());
    std::fs::write(out.join("tonebox-256.png"), big).unwrap();

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // A .res file: an empty first entry, one RT_ICON per picture and one RT_GROUP_ICON listing them.
    let mut res = vec![];
    entry(&mut res, 0, 0, 0, &[]);
    for (i, e) in entries.iter().enumerate() {
        entry(&mut res, 3, i as u16 + 1, 0x1010, e.5);
    }
    let mut group = vec![];
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for (i, e) in entries.iter().enumerate() {
        group.extend_from_slice(&[e.0, e.1, e.2, 0]);
        group.extend_from_slice(&e.3.to_le_bytes());
        group.extend_from_slice(&e.4.to_le_bytes());
        group.extend_from_slice(&(e.5.len() as u32).to_le_bytes());
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
    }
    entry(&mut res, 14, 1, 0x1030, &group);
    entry(&mut res, 16, 1, 0x0030, &version_info(product, file_name, version));
    if let Some(m) = manifest {
        entry(&mut res, 24, 1, 0x0030, m.as_bytes());
    }
    let path = out.join("tonebox.res");
    std::fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

/// One resource with a numbered type and name, neutral language.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    if kind == 0 {
        res.extend_from_slice(&[0xff, 0xff, 0, 0, 0xff, 0xff, 0, 0]);
    } else {
        res.extend_from_slice(&[0xff, 0xff]);
        res.extend_from_slice(&kind.to_le_bytes());
        res.extend_from_slice(&[0xff, 0xff]);
        res.extend_from_slice(&name.to_le_bytes());
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes()); // language: neutral
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}

/// The program's details (Explorer's Properties, Task Manager's name for it): "Tonebox".
fn version_info(product: &str, file_name: &str, version: &str) -> Vec<u8> {
    let v: Vec<u16> = version.split('.').map(|p| p.parse().unwrap_or(0)).collect();
    let (ms, ls) = (((v[0] as u32) << 16) | v[1] as u32, (v[2] as u32) << 16);
    let mut fixed = vec![];
    for d in [0xFEEF04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&d.to_le_bytes());
    }
    let text = |key: &str, value: &str| {
        let mut b = vec![];
        for c in value.encode_utf16().chain([0]) {
            b.extend_from_slice(&c.to_le_bytes());
        }
        node(key, Some((b, value.encode_utf16().count() as u16 + 1, 1)), vec![])
    };
    let table = node(
        "040904B0",
        None,
        vec![
            text("FileDescription", product),
            text("ProductName", "Tonebox"),
            text("InternalName", file_name.trim_end_matches(".exe")),
            text("OriginalFilename", file_name),
            text("FileVersion", version),
            text("ProductVersion", version),
        ],
    );
    let strings = node("StringFileInfo", None, vec![table]);
    let translation = node("Translation", Some((vec![0x09, 0x04, 0xB0, 0x04], 4, 0)), vec![]);
    let vars = node("VarFileInfo", None, vec![translation]);
    node("VS_VERSION_INFO", Some((fixed, 52, 0)), vec![strings, vars])
}

/// One block of version information: length, value length, type, key, value, children.
fn node(key: &str, value: Option<(Vec<u8>, u16, u16)>, children: Vec<Vec<u8>>) -> Vec<u8> {
    let (bytes, value_len, kind) = value.unwrap_or((vec![], 0, 1));
    let mut b = vec![0, 0];
    b.extend_from_slice(&value_len.to_le_bytes());
    b.extend_from_slice(&kind.to_le_bytes());
    for c in key.encode_utf16().chain([0]) {
        b.extend_from_slice(&c.to_le_bytes());
    }
    while b.len() % 4 != 0 {
        b.push(0);
    }
    b.extend_from_slice(&bytes);
    for child in children {
        while b.len() % 4 != 0 {
            b.push(0);
        }
        b.extend_from_slice(&child);
    }
    let len = b.len() as u16;
    b[0..2].copy_from_slice(&len.to_le_bytes());
    b
}
