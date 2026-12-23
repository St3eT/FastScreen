//! Captures one monitor or window and keeps its latest picture.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::core::Interface;
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::settings::*;
use windows_capture::window::Window;

use super::hdr::{self, Tone};
use crate::geometry::Rect;
use crate::log::log;
use crate::recorder::{RecordError, Res};

enum Target {
    /// A region inside the monitor, in monitor pixels, and the size of the monitor.
    Region(Rect, (u32, u32)),
    /// All of it, whatever size it has just now.
    Window,
}

struct Shared {
    target: Target,
    /// Brightness of white on an HDR monitor, see [`hdr::white`].
    white: Option<f32>,
    gpu: Mutex<Option<(ID3D11Device, ID3D11Texture2D)>>,
    lost: AtomicBool,
}

struct Handler {
    shared: Arc<Shared>,
    tone: Option<Tone>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Arc<Shared>;
    type Error = RecordError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        // The recorder thread uses the same device.
        unsafe {
            let _ = ctx.device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        let tone = ctx.flags.white.map(|w| Tone::new(&ctx.device, w)).transpose()?;
        Ok(Self { shared: ctx.flags, tone })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        let s = &self.shared;
        let r = match s.target {
            Target::Region(_, screen) if screen != (frame.width(), frame.height()) => {
                s.lost.store(true, Ordering::SeqCst);
                control.stop();
                return Ok(());
            }
            Target::Region(r, _) => r,
            Target::Window => Rect { x: 0, y: 0, w: frame.width() as i32, h: frame.height() as i32 },
        };
        let mut gpu = s.gpu.lock().unwrap();
        if gpu.as_ref().is_none_or(|(_, t)| size(t) != (r.w as u32, r.h as u32)) {
            *gpu = Some((frame.device().clone(), texture(frame.device(), r.w as u32, r.h as u32)?));
        }
        if let (Some((_, latest)), Some(tone)) = (&*gpu, &self.tone) {
            tone.convert(frame.as_raw_texture(), latest, (r.x, r.y))?;
        } else if let Some((_, latest)) = &*gpu {
            let area = D3D11_BOX {
                left: r.x as u32,
                top: r.y as u32,
                front: 0,
                right: r.right() as u32,
                bottom: r.bottom() as u32,
                back: 1,
            };
            unsafe {
                frame.device_context().CopySubresourceRegion(latest, 0, 0, 0, 0, frame.as_raw_texture(), 0, Some(&area));
            }
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.shared.lost.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// Width and height of a texture.
pub(super) fn size(t: &ID3D11Texture2D) -> (u32, u32) {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { t.GetDesc(&mut d) };
    (d.Width, d.Height)
}

pub(super) fn texture(device: &ID3D11Device, width: u32, height: u32) -> Res<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        ..Default::default()
    };
    let mut t = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
    t.ok_or_else(|| "no capture texture".into())
}

/// Asks a window for a new picture after it changed its size. The first one is
/// lost while the capture adapts, and a window that is still sends no other.
struct Nudge {
    window: HWND,
    bounds: (i32, i32),
    /// Size of the last picture when the window changed.
    picture: (u32, u32),
    next: Instant,
    left: u32,
}

impl Nudge {
    const WAIT: Duration = Duration::from_millis(200);

    fn new(window: HWND) -> Nudge {
        Nudge { window, bounds: extent(window), picture: (0, 0), next: Instant::now() + Self::WAIT, left: 0 }
    }

    fn check(&mut self, picture: (u32, u32)) {
        if Instant::now() < self.next {
            return;
        }
        self.next = Instant::now() + Self::WAIT;
        let bounds = extent(self.window);
        if bounds != self.bounds {
            (self.bounds, self.picture, self.left) = (bounds, picture, 3);
        } else if self.left > 0 {
            self.left = if picture == self.picture { self.left - 1 } else { 0 };
            if self.left > 0 {
                let _ = unsafe { RedrawWindow(Some(self.window), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN) };
            }
        }
    }
}

/// Width and height of a window.
fn extent(window: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(window, &mut r) };
    (r.right - r.left, r.bottom - r.top)
}

pub struct Source {
    pub device: ID3D11Device,
    shared: Arc<Shared>,
    /// `None` only while being dropped.
    control: Option<CaptureControl<Handler, RecordError>>,
    nudge: Option<Mutex<Nudge>>,
}

impl Source {
    /// `size` is the size of the video; a region one pixel larger is cropped to it.
    pub fn start((monitor, window): (isize, Option<isize>), region: Rect, size: (u32, u32), cursor: bool, _fps: u32) -> Res<Self> {
        if let Some(window) = window {
            // Some windows cannot be captured alone.
            let on = unsafe { MonitorFromWindow(HWND(window as *mut _), MONITOR_DEFAULTTONEAREST) };
            let source = Self::capture(Window::from_raw_hwnd(window as *mut _), Target::Window, hdr::white(on.0 as isize), cursor);
            match source {
                Ok(mut source) => {
                    source.nudge = Some(Mutex::new(Nudge::new(HWND(window as *mut _))));
                    return Ok(source);
                }
                Err(e) => log(&format!("window not captured, recording its place: {e}")),
            }
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(HMONITOR(monitor as *mut _), &mut info) }.as_bool() {
            return Err("the monitor is gone".into());
        }
        let RECT { left, top, right, bottom } = info.rcMonitor;
        let unscaled = region.w - size.0 as i32 <= 1 && region.h - size.1 as i32 <= 1;
        let (w, h) = if unscaled { (size.0 as i32, size.1 as i32) } else { (region.w, region.h) };
        let inside = Rect { x: region.x - left, y: region.y - top, w, h };
        let target = Target::Region(inside, ((right - left) as u32, (bottom - top) as u32));
        Self::capture(Monitor::from_raw_hmonitor(monitor as *mut _), target, hdr::white(monitor), cursor)
    }

    fn capture<T: TryInto<GraphicsCaptureItemType> + Send + 'static>(item: T, target: Target, white: Option<f32>, cursor: bool) -> Res<Self> {
        let is_window = matches!(target, Target::Window);
        let shared = Arc::new(Shared { target, white, gpu: Mutex::new(None), lost: AtomicBool::new(false) });
        let cursor = match (GraphicsCaptureApi::is_cursor_settings_supported()?, cursor) {
            (false, _) => CursorCaptureSettings::Default,
            (true, true) => CursorCaptureSettings::WithCursor,
            (true, false) => CursorCaptureSettings::WithoutCursor,
        };
        // The border of Windows shows which window is recorded and follows it.
        let border = if !is_window && GraphicsCaptureApi::is_border_settings_supported()? {
            DrawBorderSettings::WithoutBorder
        } else {
            DrawBorderSettings::Default
        };
        let settings = Settings::new(
            item,
            cursor,
            border,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            if white.is_some() { ColorFormat::Rgba16F } else { ColorFormat::Bgra8 },
            shared.clone(),
        );
        let control = Handler::start_free_threaded(settings).map_err(|e| e.to_string())?;
        let began = Instant::now();
        loop {
            let first = shared.gpu.lock().unwrap().clone();
            if let Some((device, _)) = first {
                return Ok(Self { device, shared, control: Some(control), nudge: None });
            }
            if began.elapsed() > Duration::from_secs(3) || shared.lost.load(Ordering::SeqCst) || control.is_finished() {
                let _ = control.stop();
                return Err("no picture arrived from the screen".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Whether a window is followed, and not a place on the screen.
    pub fn is_window(&self) -> bool {
        matches!(self.shared.target, Target::Window)
    }

    /// Fails once the window is closed, or the monitor is disconnected or changes its resolution.
    pub fn check(&self) -> Res<()> {
        if self.shared.lost.load(Ordering::SeqCst) || self.control.as_ref().is_none_or(|c| c.is_finished()) {
            return Err("what was recorded is gone or changed".into());
        }
        if let Some(n) = &self.nudge {
            let picture = self.shared.gpu.lock().unwrap().as_ref().map_or((0, 0), |(_, t)| size(t));
            n.lock().unwrap().check(picture);
        }
        Ok(())
    }

    pub fn with_frame(&self, f: impl FnOnce(&ID3D11Texture2D) -> Res<()>) -> Res<()> {
        match &*self.shared.gpu.lock().unwrap() {
            Some((_, latest)) => f(latest),
            None => Ok(()),
        }
    }

}

/// Capturing would otherwise go on after an error.
impl Drop for Source {
    fn drop(&mut self) {
        if let Some(c) = self.control.take() {
            let _ = c.stop();
        }
    }
}
