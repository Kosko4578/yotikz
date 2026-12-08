//! The home page's background: a picture the user chose, kept beside the app as
//! `background.<extension>` ([`file`]), read with Windows' own decoders (WIC: PNG, JPEG, BMP, GIF,
//! TIFF, and WebP where Windows has its codec) into premultiplied BGRA pixels, made no larger than
//! [`LARGEST`] on the way.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{HSTRING, Interface};

/// The extensions a background is taken with, as the open-file box offers them.
pub const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "bmp", "webp", "gif", "tif"];

/// The largest a background is kept at, each side: a window as large as a 4K screen.
const LARGEST: (u32, u32) = (3840, 2160);

/// A picture: `width` x `height` pixels, rows top to bottom, each pixel blue, green, red and
/// alpha, the colours premultiplied by the alpha.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The background beside the app (`background.<one of EXTENSIONS>`), if there is one.
pub fn file(here: &Path) -> Option<PathBuf> {
    EXTENSIONS.iter().map(|e| here.join(format!("background.{e}"))).find(|p| p.is_file())
}

/// Makes `chosen` the background: copied beside the app as `background.<its extension>`, in
/// place of any background there was. The copy's path.
pub fn set(here: &Path, chosen: &Path) -> Result<PathBuf, String> {
    let extension = chosen
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| EXTENSIONS.contains(&e.as_str()))
        .ok_or_else(|| format!("{} is not a picture the app takes ({}).", chosen.display(), EXTENSIONS.join(", ")))?;
    // Read first: the picture must decode before the one there is replaced.
    load(chosen)?;
    let to = here.join(format!("background.{extension}"));
    if to != chosen {
        let tmp = here.join(format!("background.{extension}.tmp"));
        std::fs::copy(chosen, &tmp).map_err(|e| format!("{} could not be copied: {e}", chosen.display()))?;
        clear(here);
        std::fs::rename(&tmp, &to).map_err(|e| format!("{} could not be written: {e}", to.display()))?;
    }
    Ok(to)
}

/// Removes the background beside the app, if there is one.
pub fn clear(here: &Path) {
    for e in EXTENSIONS {
        let _ = std::fs::remove_file(here.join(format!("background.{e}")));
    }
}

/// The picture in `path`, made no larger than [`LARGEST`] (its proportions kept).
pub fn load(path: &Path) -> Result<Picture, String> {
    let failed = |what: &str, e: windows::core::Error| format!("{} could not be read ({what}: {e}).", path.display());
    // SAFETY: COM on this thread (a second initialisation is answered and harmless), then WIC's
    // objects, each used while alive; the buffer is as long as CopyPixels is told.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| failed("WIC", e))?;
        let decoder = factory
            .CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| failed("no decoder for it", e))?;
        let frame = decoder.GetFrame(0).map_err(|e| failed("its picture", e))?;
        let (mut width, mut height) = (0u32, 0u32);
        frame.GetSize(&mut width, &mut height).map_err(|e| failed("its size", e))?;
        if width == 0 || height == 0 {
            return Err(format!("{} holds an empty picture.", path.display()));
        }
        let mut source: IWICBitmapSource = frame.cast().map_err(|e| failed("its picture", e))?;
        let shrink = (f64::from(LARGEST.0) / f64::from(width)).min(f64::from(LARGEST.1) / f64::from(height));
        if shrink < 1.0 {
            (width, height) = (((f64::from(width) * shrink) as u32).max(1), ((f64::from(height) * shrink) as u32).max(1));
            let scaler = factory.CreateBitmapScaler().map_err(|e| failed("a scaler", e))?;
            scaler.Initialize(&source, width, height, WICBitmapInterpolationModeFant).map_err(|e| failed("scaling", e))?;
            source = scaler.cast().map_err(|e| failed("scaling", e))?;
        }
        let converter = factory.CreateFormatConverter().map_err(|e| failed("a converter", e))?;
        converter
            .Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| failed("its colours", e))?;
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut bgra).map_err(|e| failed("its pixels", e))?;
        Ok(Picture { width, height, bgra })
    }
}

/// The part of a `width` x `height` picture shown in a `to_w` x `to_h` window it covers whole (cut
/// at two sides, never stretched): left, top, width and height in the picture's pixels.
pub fn cover(width: u32, height: u32, to_w: u32, to_h: u32) -> (u32, u32, u32, u32) {
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = (f64::from(to_w.max(1)) / w).max(f64::from(to_h.max(1)) / h);
    let (cw, ch) = ((f64::from(to_w) / scale).round().clamp(1.0, w), (f64::from(to_h) / scale).round().clamp(1.0, h));
    (((w - cw) / 2.0) as u32, ((h - ch) / 2.0) as u32, cw as u32, ch as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_covers_the_window_cut_at_two_sides() {
        // Wider than the window: cut left and right.
        assert_eq!(cover(2000, 1000, 1000, 1000), (500, 0, 1000, 1000));
        // Taller: cut top and bottom.
        assert_eq!(cover(1600, 1600, 1600, 900), (0, 350, 1600, 900));
        // The same shape: whole.
        assert_eq!(cover(3840, 2160, 1920, 1080), (0, 0, 3840, 2160));
    }

    #[test]
    fn only_pictures_are_taken() {
        let here = std::env::temp_dir();
        assert!(set(&here, Path::new("C:\\nowhere\\notes.txt")).is_err());
    }
}
