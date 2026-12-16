//! Drawing with Direct2D and DirectWrite: smooth edges, see-through layers, gradients and text
//! of any script (DirectWrite falls back to a system font for Japanese, Korean and Chinese).
//! Places are in units of 96 dots an inch, as the layout's: the target's dots an inch are the
//! window's, so Direct2D scales them.

use std::collections::HashMap;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_PRESENT_OPTIONS_IMMEDIATELY,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Bitmap,
    ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};

/// A place: left, top, right, bottom.
pub type Rect = [f32; 4];

/// Where text stands across its place.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A text format's key: size in tenths, weight, across, whether it wraps.
type FormatKey = (u32, u32, Align, bool);

/// The window's drawing: the factories (made once), and the target with what it made (again
/// when the card is lost).
pub struct Canvas {
    factory: ID2D1Factory,
    write: IDWriteFactory,
    target: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    round: Option<ID2D1StrokeStyle>,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    /// The background picture as a bitmap of the target, and the number it was made for.
    picture: Option<(u64, ID2D1Bitmap)>,
}

/// `0xRRGGBB` and an opacity as Direct2D's colour.
pub fn colour(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    let c = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: alpha.clamp(0.0, 1.0) }
}

fn rect_f(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r[0], top: r[1], right: r[2], bottom: r[3] }
}

impl Canvas {
    /// The factories; `None` where Direct2D cannot be had.
    pub fn new() -> Option<Canvas> {
        // SAFETY: plain factory creations.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            Some(Canvas { factory, write, target: None, brush: None, round: None, formats: HashMap::new(), picture: None })
        }
    }

    /// Starts a frame on `hwnd`, `w` x `h` pixels at `dpi` dots an inch: the target made or
    /// resized, and cleared to `back`. False where it cannot draw now.
    pub fn begin(&mut self, hwnd: HWND, w: u32, h: u32, dpi: f32, back: u32) -> bool {
        // SAFETY: a live window; the target is ours.
        unsafe {
            let size = D2D_SIZE_U { width: w.max(1), height: h.max(1) };
            if let Some(t) = &self.target
                && t.Resize(&size).is_err()
            {
                self.drop_target();
            }
            if self.target.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: dpi,
                    dpiY: dpi,
                    ..Default::default()
                };
                // Shown at once: the window's loop waits for the screen's refresh itself.
                let present = D2D1_PRESENT_OPTIONS_IMMEDIATELY;
                let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: size, presentOptions: present };
                let Ok(t) = self.factory.CreateHwndRenderTarget(&props, &hwnd_props) else { return false };
                self.brush = t.CreateSolidColorBrush(&colour(0, 1.0), None).ok();
                self.target = Some(t);
            }
            if self.round.is_none() {
                let props = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                };
                self.round = self.factory.CreateStrokeStyle(&props, None).ok();
            }
            let Some(t) = &self.target else { return false };
            t.SetDpi(dpi, dpi);
            t.BeginDraw();
            t.SetTransform(&Matrix3x2::identity());
            t.Clear(Some(&colour(back, 1.0)));
            true
        }
    }

    /// Ends the frame; a lost card has the target made again at the next.
    pub fn end(&mut self) {
        // SAFETY: a frame begun on our target.
        let failed = self.target.as_ref().is_some_and(|t| unsafe { t.EndDraw(None, None) }.is_err());
        if failed {
            self.drop_target();
        }
    }

    fn drop_target(&mut self) {
        self.target = None;
        self.brush = None;
        self.picture = None;
    }

    fn paint(&self, rgb: u32, alpha: f32) -> Option<&ID2D1SolidColorBrush> {
        let brush = self.brush.as_ref()?;
        // SAFETY: our brush.
        unsafe { brush.SetColor(&colour(rgb, alpha)) };
        Some(brush)
    }

    /// Fills `r` with `rgb` at `alpha`, its corners rounded by `radius`.
    pub fn fill(&self, r: Rect, rgb: u32, alpha: f32, radius: f32) {
        let (Some(t), Some(b)) = (&self.target, self.paint(rgb, alpha)) else { return };
        // SAFETY: a frame is being drawn.
        unsafe {
            if radius <= 0.0 {
                t.FillRectangle(&rect_f(r), b);
            } else {
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect_f(r), radiusX: radius, radiusY: radius }, b);
            }
        }
    }

    /// Outlines `r`, `width` wide.
    pub fn outline(&self, r: Rect, rgb: u32, alpha: f32, radius: f32, width: f32) {
        let (Some(t), Some(b)) = (&self.target, self.paint(rgb, alpha)) else { return };
        // SAFETY: a frame is being drawn.
        unsafe {
            t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect_f(r), radiusX: radius, radiusY: radius }, b, width, None);
        }
    }

    /// A disc at `(x, y)` of radius `r`.
    pub fn disc(&self, x: f32, y: f32, r: f32, rgb: u32, alpha: f32) {
        let (Some(t), Some(b)) = (&self.target, self.paint(rgb, alpha)) else { return };
        // SAFETY: a frame is being drawn.
        unsafe { t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, b) };
    }

    /// A circle's outline at `(x, y)` of radius `r`, `width` wide.
    pub fn ring(&self, x: f32, y: f32, r: f32, rgb: u32, alpha: f32, width: f32) {
        let (Some(t), Some(b)) = (&self.target, self.paint(rgb, alpha)) else { return };
        // SAFETY: a frame is being drawn.
        unsafe { t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, b, width, None) };
    }

    /// The shape through `points`, closed: filled, or outlined `width` wide (`width` > 0).
    pub fn polygon(&self, points: &[(f32, f32)], rgb: u32, alpha: f32, width: f32) {
        let (Some(t), Some(b)) = (&self.target, self.paint(rgb, alpha)) else { return };
        let Some((first, rest)) = points.split_first() else { return };
        // SAFETY: a frame is being drawn; a geometry of ours, closed before it is drawn.
        unsafe {
            let Ok(path) = self.factory.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            let filled = if width > 0.0 { D2D1_FIGURE_BEGIN_HOLLOW } else { D2D1_FIGURE_BEGIN_FILLED };
            sink.BeginFigure(Vector2 { X: first.0, Y: first.1 }, filled);
            let rest: Vec<Vector2> = rest.iter().map(|p| Vector2 { X: p.0, Y: p.1 }).collect();
            sink.AddLines(&rest);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_err() {
                return;
            }
            if width > 0.0 {
                t.DrawGeometry(&path, b, width, self.round.as_ref());
            } else {
                t.FillGeometry(&path, b, None);
            }
        }
    }

    /// Draws with `draw` at `opacity` as a whole (a layer: what overlaps in it does not show
    /// through itself).
    pub fn faded(&mut self, opacity: f32, draw: impl FnOnce(&mut Canvas)) {
        if opacity >= 0.999 {
            return draw(self);
        }
        let Some(t) = self.target.clone() else { return };
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX },
            geometricMask: std::mem::ManuallyDrop::new(None),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: opacity.clamp(0.0, 1.0),
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        // SAFETY: a frame is being drawn; the layer is popped after (Windows 8 and later make
        // the layer's surface themselves).
        unsafe { t.PushLayer(&params, None) };
        draw(self);
        // SAFETY: as above.
        unsafe { t.PopLayer() };
    }

    /// A line with round ends.
    pub fn line(&self, a: (f32, f32), b: (f32, f32), rgb: u32, alpha: f32, width: f32) {
        let (Some(t), Some(brush)) = (&self.target, self.paint(rgb, alpha)) else { return };
        // SAFETY: a frame is being drawn.
        unsafe { t.DrawLine(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 }, brush, width, self.round.as_ref()) };
    }

    /// The first `part` (0 to 1) of the line through `points`, as if drawn by a pen.
    pub fn polyline(&self, points: &[(f32, f32)], part: f32, rgb: u32, alpha: f32, width: f32) {
        let lengths: Vec<f32> = points.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).collect();
        let mut left = lengths.iter().sum::<f32>() * part.clamp(0.0, 1.0);
        for (p, len) in points.windows(2).zip(lengths) {
            if left <= 0.0 {
                break;
            }
            let f = (left / len).min(1.0);
            self.line(p[0], (p[0].0 + (p[1].0 - p[0].0) * f, p[0].1 + (p[1].1 - p[0].1) * f), rgb, alpha, width);
            left -= len;
        }
    }

    /// A gradient over `r` from `(from, from_alpha)` to `(to, to_alpha)`, top to bottom
    /// (`down`) or left to right, its corners rounded by `radius`.
    pub fn gradient(&self, r: Rect, from: (u32, f32), to: (u32, f32), down: bool, radius: f32) {
        let Some(t) = &self.target else { return };
        // SAFETY: a frame is being drawn; brushes made for it.
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: colour(from.0, from.1) },
                D2D1_GRADIENT_STOP { position: 1.0, color: colour(to.0, to.1) },
            ];
            let Ok(collection) = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let end = if down { Vector2 { X: r[0], Y: r[3] } } else { Vector2 { X: r[2], Y: r[1] } };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r[0], Y: r[1] }, endPoint: end };
            let Ok(brush) = t.CreateLinearGradientBrush(&props, None, &collection) else { return };
            if radius <= 0.0 {
                t.FillRectangle(&rect_f(r), &brush);
            } else {
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect_f(r), radiusX: radius, radiusY: radius }, &brush);
            }
        }
    }

    /// [`Canvas::text`] in `rgb` with a band of `bright` across it, its middle at `at` (0 to 1
    /// from the left of `r` to its right): the text shimmers as `at` goes.
    #[allow(clippy::too_many_arguments)]
    pub fn shimmer_text(&mut self, what: &str, r: Rect, size: f32, weight: u32, rgb: u32, bright: u32, at: f32, align: Align) {
        let Some(format) = self.format(size, weight, align, false) else { return };
        let Some(t) = &self.target else { return };
        let text: Vec<u16> = what.encode_utf16().collect();
        let (width, band) = (r[2] - r[0], (r[2] - r[0]) * 0.22);
        let mid = r[0] + width * at;
        // SAFETY: a frame is being drawn; the brush is made for it.
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: colour(rgb, 1.0) },
                D2D1_GRADIENT_STOP { position: 0.5, color: colour(bright, 1.0) },
                D2D1_GRADIENT_STOP { position: 1.0, color: colour(rgb, 1.0) },
            ];
            let Ok(collection) = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: mid - band, Y: r[1] },
                endPoint: Vector2 { X: mid + band, Y: r[1] },
            };
            let Ok(brush) = t.CreateLinearGradientBrush(&props, None, &collection) else { return };
            t.DrawText(&text, &format, &rect_f(r), &brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    fn format(&mut self, size: f32, weight: u32, align: Align, wrap: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, weight, align, wrap);
        if let Some(f) = self.formats.get(&key) {
            return Some(f.clone());
        }
        // SAFETY: plain creations and settings of a format of ours.
        unsafe {
            let make = |family| {
                self.write.CreateTextFormat(
                    family,
                    None,
                    DWRITE_FONT_WEIGHT(weight as i32),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
            };
            let f = make(w!("Segoe UI Variable Display")).or_else(|_| make(w!("Segoe UI"))).ok()?;
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            // One line is centred down its place; several start at its top.
            let _ = f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
            let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if !wrap && let Ok(sign) = self.write.CreateEllipsisTrimmingSign(&f) {
                let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = f.SetTrimming(&trimming, &sign);
            }
            self.formats.insert(key, f.clone());
            Some(f)
        }
    }

    /// `what` on one line in `r`, centred down it, cut with an ellipsis where it does not fit.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, what: &str, r: Rect, size: f32, weight: u32, rgb: u32, alpha: f32, align: Align) {
        self.text_in(what, r, size, weight, rgb, alpha, align, false);
    }

    /// [`Canvas::text`], or (`wrap`) over several lines from the top of `r`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(&mut self, what: &str, r: Rect, size: f32, weight: u32, rgb: u32, alpha: f32, align: Align, wrap: bool) {
        let Some(format) = self.format(size, weight, align, wrap) else { return };
        let (Some(t), Some(b)) = (&self.target, self.paint(rgb, alpha)) else { return };
        let text: Vec<u16> = what.encode_utf16().collect();
        // SAFETY: a frame is being drawn.
        unsafe {
            t.DrawText(&text, &format, &rect_f(r), b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// How wide `what` is on one line.
    pub fn text_width(&mut self, what: &str, size: f32, weight: u32) -> f32 {
        let Some(format) = self.format(size, weight, Align::Left, false) else { return 0.0 };
        let text: Vec<u16> = what.encode_utf16().collect();
        // SAFETY: a layout of ours, measured.
        unsafe {
            let Ok(layout) = self.write.CreateTextLayout(&text, &format, 10_000.0, 1_000.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_err() {
                return 0.0;
            }
            m.widthIncludingTrailingWhitespace
        }
    }

    /// Draws with `draw` inside `r` only.
    pub fn clip(&mut self, r: Rect, draw: impl FnOnce(&mut Canvas)) {
        let Some(t) = self.target.clone() else { return };
        // SAFETY: a frame is being drawn; the clip is popped after.
        unsafe { t.PushAxisAlignedClip(&rect_f(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        draw(self);
        // SAFETY: as above.
        unsafe { t.PopAxisAlignedClip() };
    }

    /// Draws with `draw` moved by `(dx, dy)` and scaled by `scale` around `(cx, cy)`, within
    /// whatever moves it already.
    pub fn moved(&mut self, dx: f32, dy: f32, scale: f32, (cx, cy): (f32, f32), draw: impl FnOnce(&mut Canvas)) {
        let Some(t) = self.target.clone() else { return };
        let m = Matrix3x2::scale_around(scale, scale, Vector2 { X: cx, Y: cy }) * Matrix3x2::translation(dx, dy);
        let mut outer = Matrix3x2::identity();
        // SAFETY: a frame is being drawn; the transform is put back after.
        unsafe {
            t.GetTransform(&mut outer);
            t.SetTransform(&(m * outer));
        }
        draw(self);
        // SAFETY: as above.
        unsafe { t.SetTransform(&outer) };
    }

    /// The background picture, number `key`, covering `r` at `alpha` (made into a bitmap of the
    /// target once a number).
    pub fn picture(&mut self, key: u64, p: &crate::picture::Picture, r: Rect, alpha: f32) {
        let Some(t) = &self.target else { return };
        // SAFETY: a frame is being drawn; the bitmap is made from the picture's pixels.
        unsafe {
            if self.picture.as_ref().is_none_or(|(k, _)| *k != key) {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                let size = D2D_SIZE_U { width: p.width, height: p.height };
                self.picture =
                    t.CreateBitmap(size, Some(p.bgra.as_ptr().cast()), p.width * 4, &props).ok().map(|b| (key, b));
            }
            let Some((_, bitmap)) = &self.picture else { return };
            let (w, h) = ((r[2] - r[0]).max(1.0) as u32, (r[3] - r[1]).max(1.0) as u32);
            let (x, y, cw, ch) = crate::picture::cover(p.width, p.height, w, h);
            let src = D2D_RECT_F { left: x as f32, top: y as f32, right: (x + cw) as f32, bottom: (y + ch) as f32 };
            t.DrawBitmap(bitmap, Some(&rect_f(r)), alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&src));
        }
    }
}
