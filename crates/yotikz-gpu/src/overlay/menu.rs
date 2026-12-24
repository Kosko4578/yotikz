//! The settings menu's picture (F10), drawn with Direct2D and DirectWrite into a bitmap on the
//! processor, in the app's look (`apps/launcher`, its dark theme): its ground and cards, its
//! blue accent, Segoe UI. The tab and the row under the cursor glide to their places and the
//! list scrolls smoothly; while anything moves the picture is drawn again at each present.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_MULTI_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapLockRead,
    WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoIncrementMTAUsage, CoInitializeEx};
use windows::core::{HSTRING, w};

use windows_numerics::Vector2;

use super::{MenuHit, MenuView, Picture, Tone};

/// Where the last drawing put what a click picks, in its own pixels: the tabs, the rows shown
/// (by index), their "?", the bubble if one shows, and the picture's size.
#[derive(Default, Clone)]
pub(super) struct Layout {
    pub size: [f32; 2],
    pub tabs: Vec<[f32; 4]>,
    pub rows: Vec<(usize, [f32; 4])>,
    pub help: Vec<(usize, [f32; 4])>,
    pub bubble: Option<[f32; 4]>,
}

pub(super) static LAYOUT: Mutex<Option<Layout>> = Mutex::new(None);

/// What lies at `at` (the picture's own pixels) as last drawn.
pub(super) fn hit(at: [f32; 2]) -> Option<MenuHit> {
    let layout = LAYOUT.lock().unwrap_or_else(|e| e.into_inner());
    let l = layout.as_ref()?;
    let inside = |r: &[f32; 4]| at[0] >= r[0] && at[0] < r[2] && at[1] >= r[1] && at[1] < r[3];
    // The bubble covers what is under it.
    if l.bubble.as_ref().is_some_and(inside) {
        return Some(MenuHit::Panel);
    }
    if let Some(&(i, _)) = l.help.iter().find(|(_, r)| inside(r)) {
        return Some(MenuHit::Help(i));
    }
    if let Some(i) = l.tabs.iter().position(inside) {
        return Some(MenuHit::Tab(i));
    }
    if let Some(&(i, _)) = l.rows.iter().find(|(_, r)| inside(r)) {
        return Some(MenuHit::Row(i));
    }
    (at[0] >= 0.0 && at[1] >= 0.0 && at[0] < l.size[0] && at[1] < l.size[1]).then_some(MenuHit::Panel)
}

// The app's dark theme (`apps/launcher/src/page.rs`, `DARK`).
const BACK: u32 = 0x1C1C1E;
const CARD: u32 = 0x2C2C2E;
const LINE: u32 = 0x38383A;
const TEXT: u32 = 0xF5F5F7;
const SOFT: u32 = 0xC7C7CC;
const DIM: u32 = 0x8E8E93;
const ACCENT: u32 = 0x0A84FF;
const ON_ACCENT: u32 = 0xFFFFFF;
const WARN: u32 = 0xFF9F0A;
const SUCCESS: u32 = 0x30D158;

/// The logo's shapes, on a square of 1024 (`.github/logo.png`): the shade, the blue arm, the
/// green one, each with its colour.
const LOGO: [(&[(f32, f32)], u32); 3] = [
    (&[(401.0, 340.0), (454.0, 340.0), (490.0, 391.0), (462.0, 430.0)], 0x1D212A),
    (&[(212.0, 256.0), (394.0, 256.0), (454.0, 340.0), (354.0, 340.0), (485.0, 526.0), (428.0, 606.0), (428.0, 560.0)], 0x0077D3),
    (&[(630.0, 256.0), (811.0, 256.0), (596.0, 560.0), (596.0, 768.0), (428.0, 768.0), (428.0, 670.0), (530.0, 526.0), (485.0, 461.0)], 0x00E459),
];

/// How much of the frame the panels' ground covers.
const GROUND: f32 = 0.7;

/// How long the tab, the cursor's row and the scroll take to reach their places.
const GLIDE: Duration = Duration::from_millis(170);

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

/// The factories, the text formats made, and where the moving parts are.
struct Kit {
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    wic: IWICImagingFactory,
    formats: HashMap<(u32, u32, u8, bool), IDWriteTextFormat>,
    tab: [Glide; 2],
    row: Glide,
    scroll: Glide,
    /// The category and the first row shown, as last drawn.
    category: usize,
    top: usize,
}

// SAFETY: the factories are made free-threaded (Direct2D's multi-threaded factory, DirectWrite's
// shared one, WIC's), and the kit is used under its lock alone.
unsafe impl Send for Kit {}

static KIT: Mutex<Option<Kit>> = Mutex::new(None);

/// A value going from one place to another over [`GLIDE`], easing out.
#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: Instant,
}

impl Glide {
    fn new(at: f32) -> Glide {
        Glide { from: at, to: at, since: Instant::now() }
    }

    fn at(&self, now: Instant) -> f32 {
        let k = (now.saturating_duration_since(self.since).as_secs_f32() / GLIDE.as_secs_f32()).min(1.0);
        let e = 1.0 - (1.0 - k).powi(3);
        self.from + (self.to - self.from) * e
    }

    fn set(&mut self, to: f32, now: Instant) {
        if (to - self.to).abs() > 0.01 {
            self.from = self.at(now);
            self.to = to;
            self.since = now;
        }
    }

    /// At its place at once.
    fn jump(&mut self, to: f32) {
        *self = Glide::new(to);
    }

    fn moving(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < GLIDE && (self.to - self.from).abs() > 0.01
    }
}

fn kit() -> Option<Kit> {
    // SAFETY: plain creations. COM may already be set up on this thread in another way, which
    // is fine for WIC.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        // COM stays up when this thread ends: the kit is kept, and drawn with from others.
        let _ = CoIncrementMTAUsage();
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None).ok()?;
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        Some(Kit {
            d2d,
            write,
            wic,
            formats: HashMap::new(),
            tab: [Glide::new(0.0); 2],
            row: Glide::new(0.0),
            scroll: Glide::new(0.0),
            category: usize::MAX,
            top: 0,
        })
    }
}

/// The next drawing starts with every moving part at its place (the menu was opened).
pub(super) fn opened() {
    if let Some(k) = KIT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        k.category = usize::MAX;
    }
}

fn colour(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    let c = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: alpha.clamp(0.0, 1.0) }
}

fn rect(r: [f32; 4]) -> D2D_RECT_F {
    D2D_RECT_F { left: r[0], top: r[1], right: r[2], bottom: r[3] }
}

/// Drawing on one frame of the menu's picture.
struct Pen<'a> {
    t: &'a ID2D1RenderTarget,
    kit: &'a mut Kit,
}

impl Pen<'_> {
    fn fill(&self, r: [f32; 4], rgb: u32, alpha: f32, radius: f32) {
        // SAFETY: a frame is being drawn; the brush is made for this call.
        unsafe {
            let Ok(b) = self.t.CreateSolidColorBrush(&colour(rgb, alpha), None) else { return };
            if radius <= 0.0 {
                self.t.FillRectangle(&rect(r), &b);
            } else {
                self.t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius }, &b);
            }
        }
    }

    /// The logo's shapes, `size` high, their top left corner at `(x, y)`; how wide they are.
    fn logo(&self, x: f32, y: f32, size: f32) -> f32 {
        // (they lie from 212 to 811 across and from 256 to 768 down)
        let k = size / 512.0;
        for (shape, rgb) in LOGO {
            let at: Vec<Vector2> = shape.iter().map(|p| Vector2 { X: x + (p.0 - 212.0) * k, Y: y + (p.1 - 256.0) * k }).collect();
            // SAFETY: a frame is being drawn; a geometry of ours, closed before it is drawn.
            unsafe {
                let Ok(b) = self.t.CreateSolidColorBrush(&colour(rgb, 1.0), None) else { continue };
                let Ok(path) = self.kit.d2d.CreatePathGeometry() else { continue };
                let Ok(sink) = path.Open() else { continue };
                sink.BeginFigure(at[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&at[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    self.t.FillGeometry(&path, &b, None);
                }
            }
        }
        (811.0 - 212.0) * k
    }

    fn format(&mut self, size: f32, weight: u32, align: Align, wrap: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, weight, align as u8, wrap);
        if let Some(f) = self.kit.formats.get(&key) {
            return Some(f.clone());
        }
        // SAFETY: plain creations and settings of a format of ours.
        unsafe {
            let write = &self.kit.write;
            let make = |family| {
                write.CreateTextFormat(family, None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))
            };
            let f = make(w!("Segoe UI Variable Display")).or_else(|_| make(w!("Segoe UI"))).ok()?;
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
            let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if !wrap && let Ok(sign) = write.CreateEllipsisTrimmingSign(&f) {
                let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = f.SetTrimming(&trimming, &sign);
            }
            self.kit.formats.insert(key, f.clone());
            Some(f)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, what: &str, r: [f32; 4], size: f32, weight: u32, rgb: u32, align: Align, wrap: bool) {
        if what.is_empty() {
            return;
        }
        let Some(format) = self.format(size, weight, align, wrap) else { return };
        let text: Vec<u16> = what.encode_utf16().collect();
        // SAFETY: a frame is being drawn; the brush is made for this call.
        unsafe {
            let Ok(b) = self.t.CreateSolidColorBrush(&colour(rgb, 1.0), None) else { return };
            self.t.DrawText(&text, &format, &rect(r), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// The width `what` takes on one line.
    fn width(&mut self, what: &str, size: f32, weight: u32) -> f32 {
        let Some(format) = self.format(size, weight, Align::Left, false) else { return 0.0 };
        // SAFETY: a plain layout of our text and its metrics.
        unsafe {
            let Ok(layout) = self.kit.write.CreateTextLayout(&HSTRING::from(what), &format, 10_000.0, 1_000.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_err() {
                return 0.0;
            }
            m.widthIncludingTrailingWhitespace
        }
    }

    /// The height `what` takes on lines `width` wide.
    fn height(&mut self, what: &str, size: f32, weight: u32, width: f32) -> f32 {
        let Some(format) = self.format(size, weight, Align::Left, true) else { return 0.0 };
        // SAFETY: a plain layout of our text and its metrics.
        unsafe {
            let Ok(layout) = self.kit.write.CreateTextLayout(&HSTRING::from(what), &format, width, 10_000.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_err() { 0.0 } else { m.height }
        }
    }

    /// The bubble of `item` by its "?" at `mark`, on a picture `w` x `h` at scale `s`: under it,
    /// or over it where there is no room below. Its place.
    fn bubble(&mut self, item: &super::MenuItem, mark: [f32; 4], w: f32, h: f32, s: f32) -> [f32; 4] {
        let p = |v: f32| v * s;
        let (pad, gap, edge) = (p(16.0), p(9.0), p(12.0));
        let bw = p(440.0).min(w - 2.0 * edge);
        let text_h = self.height(&item.help, p(14.0), 400, bw - 2.0 * pad).ceil();
        let bh = p(12.0) + p(24.0) + text_h + p(14.0);
        let middle = (mark[0] + mark[2]) / 2.0;
        let x = (middle - p(40.0)).min(w - edge - bw).max(edge);
        let below = mark[3] + gap + bh <= h - edge;
        let y = if below { mark[3] + gap } else { (mark[1] - gap - bh).max(edge) };
        self.fill([x - 1.0, y - 1.0, x + bw + 1.0, y + bh + 1.0], DIM, 1.0, p(13.0));
        self.fill([x, y, x + bw, y + bh], CARD, 1.0, p(12.0));
        // Its point, towards the "?".
        let rows = gap.floor() as u32;
        for i in 0..rows {
            let half = i as f32 + 1.0;
            let at = if below { y - rows as f32 + i as f32 } else { y + bh + rows as f32 - 1.0 - i as f32 };
            self.fill([middle - half - 1.0, at, middle + half + 1.0, at + 1.0], DIM, 1.0, 0.0);
            self.fill([middle - half, at, middle + half, at + 1.0], CARD, 1.0, 0.0);
        }
        // (the border under the point)
        let seam = if below { [y - 1.0, y + 1.0] } else { [y + bh - 1.0, y + bh + 1.0] };
        self.fill([middle - rows as f32, seam[0], middle + rows as f32, seam[1]], CARD, 1.0, 0.0);
        self.text(&item.label, [x + pad, y + p(10.0), x + bw - pad, y + p(32.0)], p(15.0), 700, TEXT, Align::Left, false);
        self.text(&item.help, [x + pad, y + p(36.0), x + bw - pad, y + bh], p(14.0), 400, SOFT, Align::Left, true);
        [x, y, x + bw, y + bh]
    }
}

/// A panel of the corner or the top (`super::Panel`: the performance panel, the pipelines'
/// progress) drawn in the menu's look at scale `s`: a little see-through, round corners, the
/// app's font and colours, the logo before a name row's text. A row's last span ending at the panel's edge is set flush right, a
/// head row's first span large, bars and meters drawn across the row.
pub(super) fn panel_picture(panel: &super::Panel, s: f32) -> Option<Picture> {
    use super::Band;
    let mut guard = KIT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = kit();
    }
    let kit = guard.as_mut()?;
    let p = |v: f32| v * s;
    let height_of = |band: &Band| match band {
        Band::Head => p(44.0),
        Band::Title => p(30.0),
        Band::Rule => p(9.0),
        Band::Bars(_) => p(30.0),
        Band::Meter { .. } => p(12.0),
        Band::Plain | Band::Name | Band::Selected => p(22.0),
    };
    let pad = p(14.0);
    let column = p(8.2);
    let w = (f32::from(panel.columns) * column + 2.0 * pad).max(p(220.0)).ceil();
    let h = (panel.rows.iter().map(|r| height_of(&r.band)).sum::<f32>() + 2.0 * pad - p(4.0)).ceil();
    let (wi, hi) = (w as u32, h as u32);
    let tone = |t: Tone| match t {
        Tone::Heading | Tone::Value => TEXT,
        Tone::Text => SOFT,
        Tone::Dim => DIM,
        Tone::Fixed | Tone::Later => WARN,
        Tone::Now => SUCCESS,
        Tone::Rgb([r, g, b]) => u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
    };
    // SAFETY: a bitmap and a render target of ours, drawn into, then read back.
    unsafe {
        let bitmap = kit.wic.CreateBitmap(wi, hi, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let target = kit.d2d.CreateWicBitmapRenderTarget(&bitmap, &props).ok()?;
        target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        target.BeginDraw();
        {
            let mut pen = Pen { t: &target, kit };
            target.Clear(Some(&colour(0, 0.0)));
            pen.fill([0.0, 0.0, w, h], LINE, 0.7, p(14.0));
            pen.fill([1.0, 1.0, w - 1.0, h - 1.0], BACK, GROUND, p(13.0));
            let mut y = pad - p(2.0);
            for row in &panel.rows {
                let rh = height_of(&row.band);
                match &row.band {
                    Band::Bars(bars) if !bars.is_empty() => {
                        let n = bars.len() as f32;
                        let bw = (w - 2.0 * pad) / n;
                        for (i, &(v, t)) in bars.iter().enumerate() {
                            let bh = (f32::from(v) / 255.0 * (rh - p(6.0))).max(p(1.0));
                            let x = pad + i as f32 * bw;
                            let rgb = if t == Tone::Fixed { WARN } else { ACCENT };
                            pen.fill([x, y + rh - p(3.0) - bh, x + (bw - p(0.6)).max(p(0.6)), y + rh - p(3.0)], rgb, 0.9, 0.0);
                        }
                    }
                    Band::Meter { parts, mark, .. } => {
                        let track = [pad, y + p(3.0), w - pad, y + p(7.0)];
                        pen.fill(track, LINE, 1.0, p(2.0));
                        let mut x = pad;
                        for &(share, [r, g, b]) in parts {
                            let len = f32::from(share) / 65535.0 * (w - 2.0 * pad);
                            pen.fill([x, track[1], x + len, track[3]], u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b), 1.0, 0.0);
                            x += len;
                        }
                        if let Some(m) = mark {
                            let mx = pad + f32::from(*m) / 65535.0 * (w - 2.0 * pad);
                            pen.fill([mx - p(1.0), y, mx + p(1.0), y + rh], TEXT, 1.0, 0.0);
                        }
                    }
                    Band::Rule => pen.fill([pad, y + rh / 2.0, w - pad, y + rh / 2.0 + 1.0], LINE, 1.0, 0.0),
                    _ => {
                        let head = row.band == Band::Head;
                        // The logo, small, before the name.
                        let left = if row.band == Band::Name { pad + pen.logo(pad, y + (rh - p(13.0)) / 2.0, p(13.0)) + p(6.0) } else { pad };
                        for (i, span) in row.spans.iter().enumerate() {
                            let flush_right = i > 0 && usize::from(span.column) + span.text.chars().count() >= usize::from(panel.columns);
                            let (size, weight) = if head && i == 0 { (p(28.0), 700) } else if head { (p(13.0), 600) } else { (p(13.5), if span.tone == Tone::Dim { 500 } else { 650 }) };
                            let x = if head && i > 0 && !flush_right {
                                // After the large rate: placed past it, as its columns say.
                                left + pen.width(&row.spans[0].text, p(28.0), 700) + p(6.0) + (f32::from(span.column) - f32::from(row.spans[0].text.chars().count() as u16) * 2.0 - 1.0).max(0.0) * column
                            } else {
                                left + f32::from(span.column) * column
                            };
                            let r = [if flush_right { pad } else { x }, y, w - pad, y + rh];
                            let align = if flush_right { Align::Right } else { Align::Left };
                            pen.text(&span.text, r, size, weight, tone(span.tone), align, false);
                        }
                    }
                }
                y += rh;
            }
        }
        target.EndDraw(None, None).ok()?;
        drop(target);
        let lock = bitmap.Lock(&WICRect { X: 0, Y: 0, Width: wi as i32, Height: hi as i32 }, WICBitmapLockRead.0 as u32).ok()?;
        let stride = lock.GetStride().ok()? as usize;
        let mut size = 0u32;
        let mut data = std::ptr::null_mut();
        lock.GetDataPointer(&mut size, &mut data).ok()?;
        let bytes = std::slice::from_raw_parts(data, size as usize);
        let mut pixels = Vec::with_capacity((wi * hi) as usize);
        let mut alpha = Vec::with_capacity((wi * hi) as usize);
        for y in 0..hi as usize {
            for px in bytes[y * stride..y * stride + wi as usize * 4].chunks_exact(4) {
                pixels.push([px[2], px[1], px[0]]);
                alpha.push(px[3]);
            }
        }
        Some(Picture { width: wi, height: hi, pixels, alpha: Some(alpha) })
    }
}

/// The menu's picture for an output of `width` x `height`, and whether a part of it still moves
/// (draw it again at the next present).
pub(super) fn picture(view: &MenuView, width: u32, height: u32) -> Option<(Picture, bool)> {
    let mut guard = KIT.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = kit();
    }
    let kit = guard.as_mut()?;
    let s = (height as f32 / 1080.0).clamp(0.6, 3.0) * 0.92;
    let w = (960.0 * s).min(width as f32 * 0.95).floor().max(320.0) as u32;
    let h = (680.0 * s).min(height as f32 * 0.92).floor().max(240.0) as u32;
    if w > width || h > height {
        return None;
    }
    // SAFETY: a bitmap and a render target of ours, drawn into, then read back.
    unsafe {
        let bitmap = kit.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let target = kit.d2d.CreateWicBitmapRenderTarget(&bitmap, &props).ok()?;
        target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        target.BeginDraw();
        let moving = {
            let mut pen = Pen { t: &target, kit };
            draw(&mut pen, view, w as f32, h as f32, s)
        };
        target.EndDraw(None, None).ok()?;
        drop(target);
        let lock = bitmap.Lock(&WICRect { X: 0, Y: 0, Width: w as i32, Height: h as i32 }, WICBitmapLockRead.0 as u32).ok()?;
        let stride = lock.GetStride().ok()? as usize;
        let mut size = 0u32;
        let mut data = std::ptr::null_mut();
        lock.GetDataPointer(&mut size, &mut data).ok()?;
        let bytes = std::slice::from_raw_parts(data, size as usize);
        let mut pixels = Vec::with_capacity((w * h) as usize);
        let mut alpha = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            let line = &bytes[y * stride..y * stride + w as usize * 4];
            for p in line.chunks_exact(4) {
                pixels.push([p[2], p[1], p[0]]);
                alpha.push(p[3]);
            }
        }
        Some((Picture { width: w, height: h, pixels, alpha: Some(alpha) }, moving))
    }
}

/// Draws the menu on `pen`'s frame, `w` x `h` pixels at scale `s`; whether a part still moves.
fn draw(pen: &mut Pen, view: &MenuView, w: f32, h: f32, s: f32) -> bool {
    let now = Instant::now();
    let fresh = pen.kit.category == usize::MAX;
    let p = |v: f32| v * s;
    // The ground, a little see-through, its corners round, a hairline round it.
    // SAFETY: a frame is being drawn.
    unsafe { pen.t.Clear(Some(&colour(0, 0.0))) };
    pen.fill([0.0, 0.0, w, h], LINE, 0.7, p(22.0));
    pen.fill([1.0, 1.0, w - 1.0, h - 1.0], BACK, GROUND, p(21.0));
    let mut layout = Layout { size: [w, h], ..Layout::default() };
    // The heading.
    let pad = p(32.0);
    pen.text("YOTIKZ", [pad, p(20.0), w - pad, p(38.0)], p(12.0), 800, ACCENT, Align::Left, false);
    pen.text("Settings", [pad, p(36.0), w - pad, p(74.0)], p(27.0), 700, TEXT, Align::Left, false);
    pen.text("F10 to close", [pad, p(36.0), w - pad, p(74.0)], p(13.0), 500, DIM, Align::Right, false);
    // The categories' tabs, the chosen one's pill gliding under its name.
    let (tab_y, tab_h) = (p(86.0), p(34.0));
    let mut size = p(14.0);
    let widths = |pen: &mut Pen, size: f32| view.categories.iter().map(|c| pen.width(c, size, 650) + size * 2.0).collect::<Vec<f32>>();
    let mut tabs = widths(pen, size);
    let room = w - 2.0 * pad;
    while tabs.iter().sum::<f32>() + p(6.0) * tabs.len() as f32 > room && size > p(10.0) {
        size -= p(0.5);
        tabs = widths(pen, size);
    }
    let mut x = pad;
    let mut places = Vec::with_capacity(tabs.len());
    for tw in &tabs {
        places.push((x, *tw));
        x += tw + p(6.0);
    }
    if let Some(&(tx, tw)) = places.get(view.category) {
        if fresh || pen.kit.category != view.category {
            if fresh {
                pen.kit.tab[0].jump(tx);
                pen.kit.tab[1].jump(tw);
            } else {
                pen.kit.tab[0].set(tx, now);
                pen.kit.tab[1].set(tw, now);
            }
        }
        let (gx, gw) = (pen.kit.tab[0].at(now), pen.kit.tab[1].at(now));
        pen.fill([gx, tab_y, gx + gw, tab_y + tab_h], ACCENT, 1.0, tab_h / 2.0);
    }
    layout.tabs = places.iter().map(|&(tx, tw)| [tx, tab_y, tx + tw, tab_y + tab_h]).collect();
    for (i, (name, &(tx, tw))) in view.categories.iter().zip(&places).enumerate() {
        let (rgb, weight) = if i == view.category { (ON_ACCENT, 700) } else { (SOFT, 600) };
        pen.text(name, [tx, tab_y, tx + tw, tab_y + tab_h], size, weight, rgb, Align::Center, false);
    }
    pen.fill([pad, p(134.0), w - pad, p(135.0)], LINE, 1.0, 0.0);
    // The options, the cursor's row lit, the list scrolling to keep it in view.
    let (list_top, list_bottom) = (p(146.0), h - p(178.0));
    let row_h = p(46.0);
    let shown = (((list_bottom - list_top) / row_h).floor() as usize).max(1);
    if fresh || pen.kit.category != view.category {
        pen.kit.top = 0;
    }
    let cursor = view.cursor.min(view.rows.len().saturating_sub(1));
    if cursor < pen.kit.top {
        pen.kit.top = cursor;
    } else if cursor >= pen.kit.top + shown {
        pen.kit.top = cursor + 1 - shown;
    }
    let scroll_to = pen.kit.top as f32 * row_h;
    let row_to = list_top + cursor as f32 * row_h;
    if fresh || pen.kit.category != view.category {
        pen.kit.scroll.jump(scroll_to);
        pen.kit.row.jump(row_to);
    } else {
        pen.kit.scroll.set(scroll_to, now);
        pen.kit.row.set(row_to, now);
    }
    pen.kit.category = view.category;
    let scroll = pen.kit.scroll.at(now);
    let (left, right) = (pad - p(8.0), w - pad + p(8.0));
    // SAFETY: a frame is being drawn; the clip is popped below.
    unsafe { pen.t.PushAxisAlignedClip(&rect([left, list_top, right, list_bottom]), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    if !view.rows.is_empty() {
        let lit = pen.kit.row.at(now) - scroll;
        pen.fill([left, lit + p(3.0), right, lit + row_h - p(3.0)], CARD, 0.8, p(12.0));
        pen.fill([left, lit + p(12.0), left + p(4.0), lit + row_h - p(12.0)], ACCENT, 1.0, p(2.0));
    }
    let first = (scroll / row_h).floor().max(0.0) as usize;
    let mut bubble = None;
    for (i, item) in view.rows.iter().enumerate().skip(first).take(shown + 2) {
        let y = list_top + i as f32 * row_h - scroll;
        if y >= list_top - 1.0 && y + row_h <= list_bottom + 1.0 {
            layout.rows.push((i, [left, y, right, y + row_h]));
        }
        let selected = i == cursor;
        let label_right = w * 0.58;
        let label_weight = if selected { 650 } else { 500 };
        pen.text(&item.label, [pad + p(10.0), y, label_right, y + row_h], p(15.0), label_weight, if selected { TEXT } else { SOFT }, Align::Left, false);
        // The "?" after the name, its bubble's while pointed at or clicked.
        let lw = pen.width(&item.label, p(15.0), label_weight).min(label_right - pad - p(10.0));
        let (qx, qy, qd) = (pad + p(10.0) + lw + p(9.0), y + row_h / 2.0 - p(9.0), p(18.0));
        let mark = [qx, qy, qx + qd, qy + qd];
        let asked = view.help == Some(i);
        pen.fill(mark, if asked { ACCENT } else { DIM }, if asked { 1.0 } else { 0.35 }, qd / 2.0);
        pen.text("?", mark, p(12.0), 700, if asked { ON_ACCENT } else { TEXT }, Align::Center, false);
        if y >= list_top - 1.0 && y + row_h <= list_bottom + 1.0 {
            layout.help.push((i, [mark[0] - p(5.0), mark[1] - p(5.0), mark[2] + p(5.0), mark[3] + p(5.0)]));
            if asked {
                bubble = Some((item, mark));
            }
        }
        if item.untested {
            let bx = qx + qd + p(9.0);
            let badge = "not verified";
            let bw = pen.width(badge, p(11.0), 600) + p(14.0);
            if bx + bw < w * 0.6 {
                let by = y + row_h / 2.0 - p(10.0);
                pen.fill([bx, by, bx + bw, by + p(20.0)], WARN, 0.16, p(10.0));
                pen.text(badge, [bx, by, bx + bw, by + p(20.0)], p(11.0), 600, WARN, Align::Center, false);
            }
        }
        let value_right = w - pad - p(8.0);
        if selected && view.editing {
            let text = format!("‹  {}  ›", item.value);
            let vw = pen.width(&text, p(15.0), 700) + p(24.0);
            let vy = y + row_h / 2.0 - p(15.0);
            pen.fill([value_right - vw, vy, value_right, vy + p(30.0)], ACCENT, 1.0, p(15.0));
            pen.text(&text, [value_right - vw, vy, value_right, vy + p(30.0)], p(15.0), 700, ON_ACCENT, Align::Center, false);
        } else {
            let rgb = if item.fixed { DIM } else { ACCENT };
            pen.text(&item.value, [w * 0.6, y, value_right, y + row_h], p(15.0), 650, rgb, Align::Right, false);
        }
    }
    if view.rows.is_empty() {
        pen.text("Nothing to change here on this build.", [pad, list_top, w - pad, list_top + row_h], p(15.0), 500, DIM, Align::Left, false);
    }
    // SAFETY: the clip pushed above.
    unsafe { pen.t.PopAxisAlignedClip() };
    // A thin scroll bar where the list runs past what shows.
    if view.rows.len() > shown {
        let track = [w - p(14.0), list_top, w - p(10.0), list_bottom];
        pen.fill(track, LINE, 1.0, p(2.0));
        let span = list_bottom - list_top;
        let thumb = (span * shown as f32 / view.rows.len() as f32).max(p(24.0));
        let at = list_top + (span - thumb) * (scroll / ((view.rows.len() - shown) as f32 * row_h)).clamp(0.0, 1.0);
        pen.fill([track[0], at, track[2], at + thumb], DIM, 1.0, p(2.0));
    }
    // The chosen option's card: what it does, when a change takes effect, and a note.
    let card = [pad - p(8.0), h - p(166.0), w - pad + p(8.0), h - p(58.0)];
    pen.fill(card, CARD, 0.6, p(14.0));
    let inner = [card[0] + p(18.0), card[1] + p(14.0), card[2] - p(18.0), card[3] - p(12.0)];
    pen.text(&view.about, [inner[0], inner[1], inner[2], inner[3] - p(44.0)], p(14.0), 400, SOFT, Align::Left, true);
    let effect_rgb = match view.effect_tone {
        Tone::Now => SUCCESS,
        Tone::Later => WARN,
        _ => DIM,
    };
    pen.text(&view.effect, [inner[0], inner[3] - p(42.0), inner[2], inner[3] - p(22.0)], p(13.0), 600, effect_rgb, Align::Left, false);
    pen.text(&view.note, [inner[0], inner[3] - p(21.0), inner[2], inner[3]], p(13.0), 500, WARN, Align::Left, false);
    // The keys.
    pen.text(view.hints, [pad, h - p(48.0), w - pad, h - p(18.0)], p(13.0), 500, DIM, Align::Left, false);
    let place = format!("{} / {}", if view.rows.is_empty() { 0 } else { cursor + 1 }, view.rows.len());
    pen.text(&place, [pad, h - p(48.0), w - pad, h - p(18.0)], p(13.0), 600, DIM, Align::Right, false);
    // Over all the rest.
    if let Some((item, mark)) = bubble {
        layout.bubble = Some(pen.bubble(item, mark, w, h, s));
    }
    *LAYOUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(layout);
    pen.kit.tab.iter().any(|g| g.moving(now)) || pen.kit.row.moving(now) || pen.kit.scroll.moving(now)
}

#[cfg(test)]
mod tests {
    use super::super::MenuItem;
    use super::*;

    /// The performance panel's head, the logo before the name over it.
    #[test]
    fn the_logo_is_by_the_name() {
        use super::super::{Band, Panel, Row, Span};
        let span = |column: u16, text: &str, tone| Span { column, text: text.to_owned(), tone };
        let head = |spans| Panel {
            columns: 30,
            rows: vec![
                Row { band: Band::Name, spans: vec![span(0, "Yotikz 4.2", Tone::Rgb([10, 132, 255]))] },
                Row { band: Band::Head, spans },
                Row { band: Band::Plain, spans: vec![span(0, "Upscaler", Tone::Dim), span(26, "DLSS", Tone::Value)] },
            ],
        };
        let wide = vec![span(0, "120", Tone::Heading), span(7, "(240)", Tone::Rgb([10, 132, 255])), span(13, "fps", Tone::Dim), span(23, "33.3 ms", Tone::Value)];
        let plain = vec![span(0, "31", Tone::Heading), span(5, "fps", Tone::Dim), span(23, "31.9 ms", Tone::Value)];
        for (name, spans) in [("plain", plain), ("wide", wide)] {
            let picture = panel_picture(&head(spans), 1.0).expect("a picture");
            let green = picture.pixels.iter().filter(|p| **p == [0x00, 0xE4, 0x59]).count();
            assert!(green > 15, "{green} pixels of the logo's green");
            if let Some(dir) = std::env::var_os("YOTIKZ_MENU_PICTURE") {
                let mut out = format!("P6\n{} {}\n255\n", picture.width, picture.height).into_bytes();
                out.extend(picture.pixels.iter().flatten());
                std::fs::write(std::path::Path::new(&dir).join(format!("fps-{name}.ppm")), out).expect("written");
            }
        }
    }

    /// A bubble by the first option's "?" and one by the last shown stay on the picture, and
    /// what lies under one is not hit. `YOTIKZ_MENU_PICTURE=<folder>` writes the pictures there.
    #[test]
    fn an_options_bubble_shows_by_its_mark() {
        let long = "Adds made-up pictures between the game's real ones, so motion looks smoother. It does not make the controls answer faster, and making them takes some of the card's time: the real frame rate goes down a little. Needs DLSS or FSR as the upscaler.";
        let item = |i: usize| MenuItem {
            label: ["Upscaler", "Frame generation", "Sun shadow quality", "Volumetric lighting quality"][i % 4].to_owned(),
            value: "high".to_owned(),
            fixed: false,
            untested: i % 4 > 1,
            help: long.to_owned(),
        };
        let mut view = MenuView {
            categories: vec!["Display", "Upscaling", "Shadows", "Lighting"],
            category: 0,
            rows: (0..12).map(item).collect(),
            cursor: 0,
            editing: false,
            about: "What it does.".to_owned(),
            effect: "Takes effect at once.".to_owned(),
            effect_tone: Tone::Now,
            note: String::new(),
            hints: "\u{2191}/\u{2193} move",
            help: None,
        };
        let centre = |r: [f32; 4]| [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
        let drawn = |view: &MenuView| {
            let (picture, _) = picture(view, 1920, 1080).expect("a picture");
            if let Some(dir) = std::env::var_os("YOTIKZ_MENU_PICTURE") {
                let mut out = format!("P6\n{} {}\n255\n", picture.width, picture.height).into_bytes();
                out.extend(picture.pixels.iter().flatten());
                std::fs::write(std::path::Path::new(&dir).join(format!("menu-{:?}.ppm", view.help)), out).expect("written");
            }
            LAYOUT.lock().unwrap().clone().expect("laid out")
        };
        let plain = drawn(&view);
        assert!(plain.bubble.is_none());
        assert_eq!(plain.help.len(), plain.rows.len(), "each option shown has its mark");
        for &(i, mark) in [plain.help.first(), plain.help.last()].into_iter().flatten() {
            view.help = None;
            drawn(&view);
            assert_eq!(hit(centre(mark)), Some(MenuHit::Help(i)));
            view.help = Some(i);
            let l = drawn(&view);
            let b = l.bubble.expect("its bubble");
            assert!(b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= l.size[0] && b[3] <= l.size[1], "{b:?} on the picture");
            assert_eq!(hit(centre(b)), Some(MenuHit::Panel), "covers what is under it");
            assert_eq!(hit(centre(mark)), Some(MenuHit::Help(i)), "its mark stays free");
        }
    }
}
