//! Captures one monitor and keeps the latest picture of the chosen region.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::core::Interface;
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::settings::*;

use crate::geometry::Rect;
use crate::recorder::{RecordError, Res};

struct Shared {
    /// Region inside the monitor, in monitor pixels.
    region: Rect,
    screen: (u32, u32),
    gpu: Mutex<Option<(ID3D11Device, ID3D11Texture2D)>>,
    lost: AtomicBool,
}

struct Handler(Arc<Shared>);

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Arc<Shared>;
    type Error = RecordError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        // The recorder thread uses the same device.
        unsafe {
            let _ = ctx.device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        Ok(Self(ctx.flags))
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        let s = &self.0;
        if (frame.width(), frame.height()) != s.screen {
            s.lost.store(true, Ordering::SeqCst);
            control.stop();
            return Ok(());
        }
        let r = s.region;
        let mut gpu = s.gpu.lock().unwrap();
        if gpu.is_none() {
            *gpu = Some((frame.device().clone(), texture(frame.device(), r.w as u32, r.h as u32)?));
        }
        if let Some((_, latest)) = &*gpu {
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
        self.0.lost.store(true, Ordering::SeqCst);
        Ok(())
    }
}

fn texture(device: &ID3D11Device, width: u32, height: u32) -> Res<ID3D11Texture2D> {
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

pub struct Source {
    pub device: ID3D11Device,
    shared: Arc<Shared>,
    /// `None` only while being dropped.
    control: Option<CaptureControl<Handler, RecordError>>,
}

impl Source {
    /// `size` is the size of the video; a region one pixel larger is cropped to it.
    pub fn start(monitor: isize, region: Rect, size: (u32, u32), cursor: bool, _fps: u32) -> Res<Self> {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !unsafe { GetMonitorInfoW(HMONITOR(monitor as *mut _), &mut info) }.as_bool() {
            return Err("the monitor is gone".into());
        }
        let RECT { left, top, right, bottom } = info.rcMonitor;
        let unscaled = region.w - size.0 as i32 <= 1 && region.h - size.1 as i32 <= 1;
        let (w, h) = if unscaled { (size.0 as i32, size.1 as i32) } else { (region.w, region.h) };
        let shared = Arc::new(Shared {
            region: Rect { x: region.x - left, y: region.y - top, w, h },
            screen: ((right - left) as u32, (bottom - top) as u32),
            gpu: Mutex::new(None),
            lost: AtomicBool::new(false),
        });
        let cursor = match (GraphicsCaptureApi::is_cursor_settings_supported()?, cursor) {
            (false, _) => CursorCaptureSettings::Default,
            (true, true) => CursorCaptureSettings::WithCursor,
            (true, false) => CursorCaptureSettings::WithoutCursor,
        };
        let border = if GraphicsCaptureApi::is_border_settings_supported()? {
            DrawBorderSettings::WithoutBorder
        } else {
            DrawBorderSettings::Default
        };
        let settings = Settings::new(
            Monitor::from_raw_hmonitor(monitor as *mut _),
            cursor,
            border,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Default,
            DirtyRegionSettings::Default,
            ColorFormat::Bgra8,
            shared.clone(),
        );
        let control = Handler::start_free_threaded(settings).map_err(|e| e.to_string())?;
        let began = Instant::now();
        loop {
            let first = shared.gpu.lock().unwrap().clone();
            if let Some((device, _)) = first {
                return Ok(Self { device, shared, control: Some(control) });
            }
            if began.elapsed() > Duration::from_secs(3) || shared.lost.load(Ordering::SeqCst) || control.is_finished() {
                let _ = control.stop();
                return Err("no picture arrived from the screen".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Fails once the monitor is disconnected or changes its resolution.
    pub fn check(&self) -> Res<()> {
        if self.shared.lost.load(Ordering::SeqCst) || self.control.as_ref().is_none_or(|c| c.is_finished()) {
            return Err("the monitor was disconnected or changed".into());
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
