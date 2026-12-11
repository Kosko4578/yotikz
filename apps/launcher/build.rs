//! Puts the app's icon (`res/yotikz.ico`) in the program, as Explorer and the
//! window show it: a resource file written here (the icon's images as
//! `RT_ICON` resources and their directory as `RT_GROUP_ICON` 1, the format
//! `rc.exe` writes) and handed to the linker, which takes `.res` files as
//! they are. No resource compiler is needed.

use std::path::PathBuf;

/// The resource the window's class loads (`main.rs` `ICON`).
const ICON: u16 = 1;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=res/yotikz.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let ico = std::fs::read("res/yotikz.ico").expect("res/yotikz.ico");
    let res = resources(&ico).expect("res/yotikz.ico is not an icon file");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("icon.res");
    std::fs::write(&out, res).expect("the resource file");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// A resource file of the images of `ico` (an icon file: a directory of
/// 16-byte entries, each image's size and offset in the file).
fn resources(ico: &[u8]) -> Option<Vec<u8>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?));
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = usize::from(u16_at(4)?);
    // The empty entry a 32-bit resource file starts with.
    let mut res = Vec::new();
    entry(&mut res, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for i in 0..count {
        let at = 6 + i * 16;
        let (size, offset) = (u32_at(at + 8)? as usize, u32_at(at + 12)? as usize);
        let image = ico.get(offset..offset + size)?;
        let id = i as u16 + 1;
        entry(&mut res, 3, id, image);
        // The directory entry as the file has it, its last field the image's id
        // in place of its offset.
        group.extend_from_slice(ico.get(at..at + 12)?);
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut res, 14, ICON, &group);
    Some(res)
}

/// One resource of type `kind` and name `id` (both numbers), language
/// neutral, its data `data`, each part on a 4-byte boundary.
fn entry(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    let mut header = Vec::new();
    header.extend_from_slice(&(data.len() as u32).to_le_bytes());
    header.extend_from_slice(&32u32.to_le_bytes());
    for number in [kind, id] {
        header.extend_from_slice(&0xFFFFu16.to_le_bytes());
        header.extend_from_slice(&number.to_le_bytes());
    }
    // Data version, memory flags (moveable, pure, discardable for real ones),
    // language, version, characteristics.
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(&(if kind == 0 { 0u16 } else { 0x1030 }).to_le_bytes());
    header.extend_from_slice(&0u16.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&header);
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}
