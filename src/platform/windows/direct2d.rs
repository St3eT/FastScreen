//! Drawing with Direct2D.

use std::mem::ManuallyDrop;

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{E_INVALIDARG, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use super::shell::main_window;
use crate::ui::canvas::{Align, Font, R, UPHILL};

/// A picture uploaded for drawing.
pub type Bitmap = ID2D1Bitmap;

fn d2d(r: R) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

type FormatKey = (Font, u32, Align, bool);

thread_local! {
    static WRITE: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("DirectWrite is part of Windows");
    static FORMATS: RefCell<HashMap<FormatKey, IDWriteTextFormat>> = RefCell::new(HashMap::new());
}

fn format(font: Font, size: f32, align: Align, wrap: bool) -> Result<IDWriteTextFormat> {
    let key = (font, size.to_bits(), align, wrap);
    if let Some(f) = FORMATS.with_borrow(|m| m.get(&key).cloned()) {
        return Ok(f);
    }
    let f = WRITE.with(|factory| unsafe {
        let (family, weight) = match font {
            Font::Text => (w!("Segoe UI"), DWRITE_FONT_WEIGHT_NORMAL),
            Font::Bold => (w!("Segoe UI"), DWRITE_FONT_WEIGHT_SEMI_BOLD),
        };
        let f = factory.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        f.SetTextAlignment(match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        })?;
        if wrap {
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
        } else {
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            f.SetTrimming(&trimming, &factory.CreateEllipsisTrimmingSign(&f)?)?;
        }
        Result::Ok(f)
    })?;
    FORMATS.with_borrow_mut(|m| m.insert(key, f.clone()));
    Ok(f)
}

/// Width and height of `text`; with `width` it wraps to that width.
pub fn measure(text: &str, font: Font, size: f32, width: Option<f32>) -> (f32, f32) {
    let go = || -> Result<(f32, f32)> {
        let f = format(font, size, Align::Left, width.is_some())?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        WRITE.with(|factory| unsafe {
            let layout = factory.CreateTextLayout(&wide, &f, width.unwrap_or(1e5), 1e5)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            Ok((m.widthIncludingTrailingWhitespace.ceil(), m.height.ceil()))
        })
    };
    go().unwrap_or((text.chars().count() as f32 * size * 0.6, size * 1.4))
}

pub struct Canvas {
    target: ID2D1RenderTarget,
    /// The same target when it is a window.
    window: Option<ID2D1HwndRenderTarget>,
    brush: ID2D1SolidColorBrush,
}

fn color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    let part = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: alpha }
}

fn factory() -> Result<ID2D1Factory> {
    thread_local! {
        // Never released: doing so while the thread ends upsets the graphics driver.
        static FACTORY: ManuallyDrop<Result<ID2D1Factory>> = ManuallyDrop::new(unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) });
    }
    FACTORY.with(|f| (**f).clone())
}

/// Needs two points or more: Direct2D crashes on an empty list of lines, such
/// as that of a pen that was pressed and has not moved yet.
fn geometry(points: &[(f32, f32)], closed: bool) -> Result<ID2D1PathGeometry> {
    let [first, rest @ ..] = points else { return Err(E_INVALIDARG.into()) };
    if rest.is_empty() {
        return Err(E_INVALIDARG.into());
    }
    let point = |p: &(f32, f32)| Vector2 { X: p.0, Y: p.1 };
    unsafe {
        let shape = factory()?.CreatePathGeometry()?;
        let sink = shape.Open()?;
        sink.BeginFigure(point(first), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLines(&rest.iter().map(point).collect::<Vec<_>>());
        sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        sink.Close()?;
        Ok(shape)
    }
}

fn properties() -> D2D1_RENDER_TARGET_PROPERTIES {
    let pixel = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
    D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: pixel, dpiX: 96.0, dpiY: 96.0, ..Default::default() }
}

pub(super) fn for_window(hwnd: HWND, width: u32, height: u32) -> Result<Canvas> {
    Canvas::new(hwnd, width, height)
}

/// Draws over a picture on the graphics card.
pub(super) fn for_texture(texture: &ID3D11Texture2D) -> Result<Canvas> {
    let surface: IDXGISurface = texture.cast()?;
    Canvas::on(unsafe { factory()?.CreateDxgiSurfaceRenderTarget(&surface, &properties()) }?, None)
}

/// Loads the graphics driver.
pub fn warm_up() {
    drop(Canvas::new(main_window(), 1, 1));
}

/// Draws over top-down BGRA pixels, which become opaque.
pub fn paint_over(width: u32, height: u32, bgra: &mut [u8], draw: impl FnOnce(&Canvas)) -> Result<()> {
    unsafe {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let result = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
            let old = SelectObject(dc, bitmap.into());
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), bgra.len());
            pixels.copy_from_slice(bgra);
            let go = || {
                let target = factory()?.CreateDCRenderTarget(&properties())?;
                target.BindDC(dc, &RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 })?;
                let canvas = Canvas::on(target.cast()?, None)?;
                canvas.begin();
                draw(&canvas);
                canvas.end()
            };
            let done: Result<()> = go();
            let _ = GdiFlush();
            if done.is_ok() {
                bgra.copy_from_slice(pixels);
                bgra.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            done
        });
        let _ = DeleteDC(dc);
        result
    }
}

impl Canvas {
    fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self> {
        let window = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width, height },
            presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
        };
        unsafe {
            let target = factory()?.CreateHwndRenderTarget(&properties(), &window)?;
            Self::on(target.cast()?, Some(target))
        }
    }

    fn on(target: ID2D1RenderTarget, window: Option<ID2D1HwndRenderTarget>) -> Result<Self> {
        unsafe {
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&color(0, 1.0), None)?;
            Ok(Self { target, window, brush })
        }
    }

    pub fn resize(&self, width: u32, height: u32) {
        if let Some(w) = &self.window {
            unsafe {
                let _ = w.Resize(&D2D_SIZE_U { width, height });
            }
        }
    }

    pub fn begin(&self) {
        unsafe { self.target.BeginDraw() }
    }

    /// Fails when the graphics device was lost and the canvas must be recreated.
    pub fn end(&self) -> Result<()> {
        unsafe { self.target.EndDraw(None, None) }
    }

    fn paint(&self, rgb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(rgb, alpha)) };
        &self.brush
    }

    pub fn fill(&self, r: R, rgb: u32, alpha: f32) {
        unsafe { self.target.FillRectangle(&d2d(r), self.paint(rgb, alpha)) }
    }

    pub fn fill_round(&self, r: R, radius: f32, rgb: u32) {
        let rr = D2D1_ROUNDED_RECT { rect: d2d(r), radiusX: radius, radiusY: radius };
        unsafe { self.target.FillRoundedRectangle(&rr, self.paint(rgb, 1.0)) }
    }

    pub fn stroke_round(&self, r: R, radius: f32, width: f32, rgb: u32) {
        let rr = D2D1_ROUNDED_RECT { rect: d2d(r.inset(width / 2.0)), radiusX: radius, radiusY: radius };
        unsafe { self.target.DrawRoundedRectangle(&rr, self.paint(rgb, 1.0), width, None) }
    }

    /// Moves everything drawn from now on.
    pub fn shift(&self, x: f32, y: f32) {
        unsafe { self.target.SetTransform(&Matrix3x2::translation(x, y)) }
    }

    /// Limits drawing to `r` until [`Canvas::unclip`].
    pub fn clip(&self, r: R) {
        unsafe { self.target.PushAxisAlignedClip(&d2d(r), D2D1_ANTIALIAS_MODE_ALIASED) }
    }

    pub fn unclip(&self) {
        unsafe { self.target.PopAxisAlignedClip() }
    }

    pub fn polygon(&self, points: &[(f32, f32)], rgb: u32) {
        if let Ok(shape) = geometry(points, true) {
            unsafe { self.target.FillGeometry(&shape, self.paint(rgb, 1.0), None) }
        }
    }

    /// A line through the points with round ends and corners.
    pub fn line(&self, points: &[(f32, f32)], closed: bool, width: f32, rgb: u32, alpha: f32) {
        let round = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 1.0,
            ..Default::default()
        };
        let go = || -> Result<()> {
            unsafe {
                let style = factory()?.CreateStrokeStyle(&round, None)?;
                self.target.DrawGeometry(&geometry(points, closed)?, self.paint(rgb, alpha), width, &style);
            }
            Ok(())
        };
        let _ = go();
    }

    /// One line, centred vertically, shortened with an ellipsis.
    pub fn text(&self, r: R, text: &str, font: Font, size: f32, align: Align, rgb: u32) {
        self.write(r, text, font, size, align, rgb, false);
    }

    /// Several lines from the top.
    pub fn paragraph(&self, r: R, text: &str, size: f32, rgb: u32) {
        self.write(r, text, Font::Text, size, Align::Left, rgb, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, r: R, text: &str, font: Font, size: f32, align: Align, rgb: u32, wrap: bool) {
        let Ok(f) = format(font, size, align, wrap) else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.target.DrawText(&wide, &f, &d2d(r), self.paint(rgb, 1.0), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// The text turned by [`UPHILL`], with its middle at each of `places`.
    pub fn uphill(&self, places: &[(f32, f32)], text: &str, size: f32, rgb: u32, alpha: f32) {
        let Ok(f) = format(Font::Bold, size, Align::Center, false) else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let (w, h) = measure(text, Font::Bold, size, None);
        // Wider than the text, so it is never shortened.
        let r = d2d(R::new(-w / 2.0 - size, -h / 2.0, w + 2.0 * size, h));
        let (sin, cos) = UPHILL.sin_cos();
        let mut before = Matrix3x2::default();
        unsafe {
            self.target.GetTransform(&mut before);
            let brush = self.paint(rgb, alpha);
            for (x, y) in places {
                let turned = Matrix3x2 { M11: cos, M12: sin, M21: -sin, M22: cos, M31: x + before.M31, M32: y + before.M32 };
                self.target.SetTransform(&turned);
                self.target.DrawText(&wide, &f, &r, brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            }
            self.target.SetTransform(&before);
        }
    }

    /// Uploads top-down BGRA pixels.
    pub fn bitmap(&self, width: u32, height: u32, bgra: &[u8]) -> Result<Bitmap> {
        let pixel = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
        let properties = D2D1_BITMAP_PROPERTIES { pixelFormat: pixel, dpiX: 96.0, dpiY: 96.0 };
        debug_assert!(bgra.len() >= (width * height * 4) as usize);
        unsafe { self.target.CreateBitmap(D2D_SIZE_U { width, height }, Some(bgra.as_ptr().cast()), width * 4, &properties) }
    }

    pub fn image(&self, bitmap: &Bitmap, r: R) {
        unsafe {
            self.target.DrawBitmap(bitmap, Some(&d2d(r)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        }
    }
}
