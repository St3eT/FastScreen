//! Recording trial and A/V sync meter. Records a flashing, beeping window and
//! measures how far apart the flash and the beep end up in the file.
//!
//! trial [--seconds N] [--pause-at N] [--pause-for N] [--pauses N] [--fps 30|60] out.mp4
//! trial --verify file.mp4 [--expect-seconds N]
//! trial --probe

use std::collections::VecDeque;
use std::error::Error;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, Interface, w};
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::*;

type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;
const S: i64 = 10_000_000;
const RATE: i64 = 48_000;
const W: u32 = 1280;
const H: u32 = 720;
/// The signal fires every 2 s, half a second after an even second.
const PERIOD: i64 = 2 * S;
const PHASE: i64 = S / 2;
const PULSE: i64 = S / 10;

static EPOCH: AtomicI64 = AtomicI64::new(i64::MAX);
static DONE: AtomicBool = AtomicBool::new(false);

fn now() -> i64 {
    let (mut c, mut f) = (0, 0);
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (c as i128 * S as i128 / f as i128) as i64
}

fn pulse_on(t: i64) -> bool {
    let e = EPOCH.load(SeqCst);
    e != i64::MAX && t >= e && (t - e - PHASE).rem_euclid(PERIOD) < PULSE
}

fn arg(name: &str, default: i64) -> i64 {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() -> Res<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--probe") {
        return probe();
    }
    if let Some(i) = args.iter().position(|a| a == "--verify") {
        return verify(&args[i + 1], arg("--expect-seconds", 0) * S);
    }
    record(args.last().ok_or("missing output file")?)
}

// ---------------------------------------------------------------- signal

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let color = if pulse_on(now()) { WHITE_BRUSH } else { BLACK_BRUSH };
            FillRect(dc, &ps.rcPaint, HBRUSH(GetStockObject(color).0));
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}

fn signal_window(x: i32, y: i32) -> Res<()> {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: w!("trial"), ..Default::default() };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("trial"), w!("Fastscreen trial"), WS_POPUP, x, y, 640, 360, None, None, Some(hinst), None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut shown = false;
        let mut msg = MSG::default();
        while !DONE.load(SeqCst) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
            let on = pulse_on(now());
            if on != shown {
                shown = on;
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}

fn wave() -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None)
}

fn signal_beep() -> Res<()> {
    let _ = wasapi::initialize_mta();
    let mut client = DeviceEnumerator::new()?.get_default_device(Direction::Render)?.get_iaudioclient()?;
    let mode = StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: S / 50 };
    client.initialize_client(&wave(), Direction::Render, mode, None)?;
    let out = client.get_audiorenderclient()?;
    client.start_stream()?;
    let mut phase = 0f32;
    while !DONE.load(SeqCst) {
        let free = client.get_available_space_in_frames()?;
        let queued = client.get_current_padding()? as i64;
        let start = now() + queued * S / RATE;
        let mut data = Vec::with_capacity(free as usize * 8);
        for i in 0..free as i64 {
            let v = if pulse_on(start + i * S / RATE) { phase.sin() * 0.1 } else { 0.0 };
            phase = (phase + std::f32::consts::TAU * 1000.0 / RATE as f32) % std::f32::consts::TAU;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        if free > 0 {
            out.write_to_device(&data, None)?;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    Ok(())
}

// ---------------------------------------------------------------- capture

#[derive(Default)]
struct Shared {
    region: (u32, u32),
    gpu: Mutex<Option<(ID3D11Device, ID3D11Texture2D)>>,
}

struct Capture(Arc<Shared>);

impl GraphicsCaptureApiHandler for Capture {
    type Flags = Arc<Shared>;
    type Error = Box<dyn Error + Send + Sync>;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        unsafe {
            let _ = ctx.device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        }
        Ok(Self(ctx.flags))
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, _: InternalCaptureControl) -> Result<(), Self::Error> {
        let mut gpu = self.0.gpu.lock().unwrap();
        if gpu.is_none() {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: W, Height: H, MipLevels: 1, ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let mut t = None;
            unsafe { frame.device().CreateTexture2D(&desc, None, Some(&mut t))? };
            *gpu = Some((frame.device().clone(), t.unwrap()));
        }
        let (x, y) = self.0.region;
        let b = D3D11_BOX { left: x, top: y, front: 0, right: x + W, bottom: y + H, back: 1 };
        let last = &gpu.as_ref().unwrap().1;
        unsafe { frame.device_context().CopySubresourceRegion(last, 0, 0, 0, 0, frame.as_raw_texture(), 0, Some(&b)) };
        Ok(())
    }
}

// ---------------------------------------------------------------- encoder

fn ratio(a: u32, b: u32) -> u64 {
    ((a as u64) << 32) | b as u64
}

fn video_type(subtype: &GUID, w: u32, h: u32, fps: u32) -> Res<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ratio(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ratio(fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, ratio(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

fn audio_type(subtype: &GUID) -> Res<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        Ok(t)
    }
}

struct Encoder {
    writer: IMFSinkWriter,
    video: u32,
    audio: u32,
    allocator: IMFVideoSampleAllocatorEx,
    vctx: ID3D11VideoContext,
    vdev: ID3D11VideoDevice,
    en: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
}

impl Encoder {
    fn new(path: &str, device: &ID3D11Device, w: u32, h: u32, fps: u32, hw: bool) -> Res<Self> {
        unsafe {
            let mut token = 0;
            let mut mgr = None;
            MFCreateDXGIDeviceManager(&mut token, &mut mgr)?;
            let mgr = mgr.unwrap();
            mgr.ResetDevice(device, token)?;

            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 4)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hw as u32)?;
            if hw {
                attrs.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &mgr)?;
            }
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &attrs)?;

            let out = video_type(&MFVideoFormat_H264, w, h, fps)?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, 12_000_000)?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video = writer.AddStream(&out)?;
            let input = video_type(&MFVideoFormat_NV12, w, h, fps)?;
            writer.SetInputMediaType(video, &input, None)?;

            let aac = audio_type(&MFAudioFormat_AAC)?;
            aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)?;
            let audio = writer.AddStream(&aac)?;
            let pcm = audio_type(&MFAudioFormat_PCM)?;
            pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE as u32 * 4)?;
            writer.SetInputMediaType(audio, &pcm, None)?;
            writer.BeginWriting()?;

            let mut raw = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw)?;
            let allocator = IMFVideoSampleAllocatorEx::from_raw(raw);
            allocator.SetDirectXManager(&mgr)?;
            let mut a = None;
            MFCreateAttributes(&mut a, 2)?;
            let a = a.unwrap();
            a.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
            allocator.InitializeSampleAllocatorEx(4, 12, &a, &input)?;

            let vdev: ID3D11VideoDevice = device.cast()?;
            let vctx: ID3D11VideoContext = device.GetImmediateContext()?.cast()?;
            let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate, InputWidth: W, InputHeight: H,
                OutputFrameRate: rate, OutputWidth: w, OutputHeight: h,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };
            let en = vdev.CreateVideoProcessorEnumerator(&desc)?;
            let vp = vdev.CreateVideoProcessor(&en, 0)?;
            // RGB full range in, BT.709 studio range out.
            vctx.VideoProcessorSetStreamColorSpace(&vp, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 });
            vctx.VideoProcessorSetOutputColorSpace(&vp, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (1 << 2) | (1 << 4) });
            Ok(Self { writer, video, audio, allocator, vctx, vdev, en, vp })
        }
    }

    /// Returns false when every buffer is still being encoded (frame dropped).
    fn frame(&self, src: &ID3D11Texture2D, ts: i64, fps: u32) -> Res<bool> {
        unsafe {
            let sample = match self.allocator.AllocateSample() {
                Ok(s) => s,
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(false),
                Err(e) => return Err(e.into()),
            };
            let buf = sample.GetBufferByIndex(0)?;
            let dx: IMFDXGIBuffer = buf.cast()?;
            let mut raw = std::ptr::null_mut();
            dx.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            let tex = ID3D11Texture2D::from_raw(raw);
            let slice = dx.GetSubresourceIndex()?;

            let ivd = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            let mut iv = None;
            self.vdev.CreateVideoProcessorInputView(src, &self.en, &ivd, Some(&mut iv))?;
            let mut ovd = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            if slice > 0 {
                ovd.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
                ovd.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 };
            }
            let mut ov = None;
            self.vdev.CreateVideoProcessorOutputView(&tex, &self.en, &ovd, Some(&mut ov))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(iv), ..Default::default() };
            let blt = self.vctx.VideoProcessorBlt(&self.vp, ov.as_ref().unwrap(), 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            blt?;

            buf.SetCurrentLength(buf.GetMaxLength()?)?;
            sample.SetSampleTime(ts)?;
            sample.SetSampleDuration(S / fps as i64)?;
            self.writer.WriteSample(self.video, &sample)?;
            Ok(true)
        }
    }

    fn sound(&self, pcm: &[i16], ts: i64) -> Res<()> {
        if pcm.is_empty() {
            return Ok(());
        }
        unsafe {
            let bytes = std::mem::size_of_val(pcm);
            let buf = MFCreateMemoryBuffer(bytes as u32)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), p, bytes);
            buf.Unlock()?;
            buf.SetCurrentLength(bytes as u32)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buf)?;
            s.SetSampleTime(ts)?;
            s.SetSampleDuration(pcm.len() as i64 / 2 * S / RATE)?;
            self.writer.WriteSample(self.audio, &s)?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- record

fn record(path: &str) -> Res<()> {
    let seconds = arg("--seconds", 30) * S;
    let fps = arg("--fps", 30) as u32;
    let (pause_at, pause_for, mut pauses) = (arg("--pause-at", 0) * S, arg("--pause-for", 0) * S, arg("--pauses", 1));
    if pause_at == 0 || pause_for == 0 {
        pauses = 0;
    }
    // Pause k covers [k*pause_at + (k-1)*pause_for, k*(pause_at + pause_for)).
    let media = move |t: i64| -> Option<i64> {
        for k in 1..=pauses {
            let from = k * pause_at + (k - 1) * pause_for;
            if t < from {
                return Some(t - (k - 1) * pause_for);
            }
            if t < from + pause_for {
                return None;
            }
        }
        Some(t - pauses * pause_for)
    };

    let monitor = Monitor::primary()?;
    let (mw, mh) = (monitor.width()?, monitor.height()?);
    let region = ((mw - W) / 2, (mh - H) / 2);
    let win = std::thread::spawn(move || signal_window(region.0 as i32 + 320, region.1 as i32 + 180));
    let beep = std::thread::spawn(signal_beep);

    let shared = Arc::new(Shared { region, ..Default::default() });
    let border = if windows_capture::graphics_capture_api::GraphicsCaptureApi::is_border_settings_supported()? {
        DrawBorderSettings::WithoutBorder
    } else {
        DrawBorderSettings::Default
    };
    let settings = Settings::new(
        monitor, CursorCaptureSettings::Default, border, SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default, DirtyRegionSettings::Default, ColorFormat::Bgra8, shared.clone(),
    );
    let control = Capture::start_free_threaded(settings).map_err(|e| e.to_string())?;
    let (device, last) = loop {
        if let Some(g) = shared.gpu.lock().unwrap().clone() {
            break g;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let enc = Encoder::new(path, &device, W, H, fps, true)?;

    let mut client = DeviceEnumerator::new()?.get_default_device(Direction::Render)?.get_iaudioclient()?;
    let mode = StreamMode::PollingShared { autoconvert: true, buffer_duration_hns: S / 2 };
    client.initialize_client(&wave(), Direction::Capture, mode, None)?;
    let cap = client.get_audiocaptureclient()?;
    client.start_stream()?;

    let epoch = now();
    EPOCH.store(epoch, SeqCst);
    let end = media(seconds).unwrap_or(seconds);
    let mut mix: VecDeque<f32> = VecDeque::new(); // interleaved, starts at frame `written`
    let mut written = 0i64;
    let mut expect = -1i64; // frame index the next packet should continue at
    let (mut last_index, mut frames, mut dropped, mut packets) = (-1i64, 0u32, 0u32, 0u32);
    let mut busiest = 0i64;
    loop {
        let t = now() - epoch;
        if t < seconds && let Some(m) = media(t) {
            let index = m * fps as i64 / S;
            if index > last_index {
                last_index = index;
                let began = now();
                if enc.frame(&last, index * S / fps as i64, fps)? { frames += 1 } else { dropped += 1 }
                busiest = busiest.max(now() - began);
            }
        }
        while cap.get_next_packet_size()?.unwrap_or(0) > 0 {
            let mut raw = VecDeque::new();
            let info = cap.read_from_device_to_deque(&mut raw)?;
            packets += 1;
            let Some(m) = media(info.timestamp as i64 - epoch).filter(|m| *m >= 0) else { expect = -1; continue };
            let raw: Vec<u8> = raw.into();
            let mut at = m * RATE / S;
            if expect >= 0 && (at - expect).abs() < RATE / 100 {
                at = expect;
            }
            expect = at + raw.len() as i64 / 8;
            for (i, b) in raw.chunks_exact(4).enumerate() {
                let pos = (at - written) * 2 + i as i64;
                if pos < 0 { continue }
                if mix.len() <= pos as usize { mix.resize(pos as usize + 1, 0.0) }
                mix[pos as usize] += f32::from_le_bytes(b.try_into().unwrap());
            }
        }
        // Audio is written 200 ms late so every packet has arrived.
        let until = match media(t - S / 5) { Some(m) => m.clamp(0, end), None => written * S / RATE };
        let n = until * RATE / S - written;
        if n > 0 {
            if mix.len() < n as usize * 2 { mix.resize(n as usize * 2, 0.0) }
            let pcm: Vec<i16> = mix.drain(..n as usize * 2).map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
            enc.sound(&pcm, written * S / RATE)?;
            written += n;
        }
        if t > seconds + S / 2 { break }
        std::thread::sleep(Duration::from_millis(1));
    }
    let began = now();
    unsafe { enc.writer.Finalize()? };
    println!("frames {frames}, dropped {dropped}, audio packets {packets}, slowest frame {} ms, finalize {} ms", busiest / 10_000, (now() - began) / 10_000);
    DONE.store(true, SeqCst);
    let _ = control.stop();
    win.join().unwrap()?;
    beep.join().unwrap()?;
    Ok(())
}

// ---------------------------------------------------------------- verify

fn verify(path: &str, expect: i64) -> Res<()> {
    let (mut flashes, mut beeps) = (vec![], vec![]);
    let (mut frames, mut video_end, mut audio_end) = (0u32, 0i64, 0i64);
    let size;
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.unwrap();
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs)?;
        let (vs, aus) = (MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32);
        let v = MFCreateMediaType()?;
        v.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        v.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        reader.SetCurrentMediaType(vs, None, &v)?;
        reader.SetCurrentMediaType(aus, None, &audio_type(&MFAudioFormat_PCM)?)?;
        let fs = reader.GetCurrentMediaType(vs)?.GetUINT64(&MF_MT_FRAME_SIZE)?;
        size = ((fs >> 32) as u32, fs as u32);

        let mut was = false;
        let (mut quiet_since, mut block, mut block_start) = (0i64, Vec::<f32>::new(), 0i64);
        for stream in [vs, aus] {
            loop {
                let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
                reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
                if let Some(s) = sample {
                    let end = ts + s.GetSampleDuration().unwrap_or(0);
                    let buf = s.ConvertToContiguousBuffer()?;
                    let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                    buf.Lock(&mut p, None, Some(&mut len))?;
                    let data = std::slice::from_raw_parts(p, len as usize);
                    if stream == vs {
                        frames += 1;
                        video_end = video_end.max(end);
                        let px = ((size.1 / 2) * size.0 + size.0 / 2) as usize * 4;
                        let on = data[px + 1] > 128;
                        if on && !was { flashes.push(ts) }
                        was = on;
                    } else {
                        audio_end = audio_end.max(end);
                        if block.is_empty() { block_start = ts }
                        for c in data.chunks_exact(4) {
                            block.push(i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0);
                            if block.len() == 240 {
                                // 1 kHz amplitude over 5 ms, so other sounds matter little.
                                let (mut re, mut im) = (0f32, 0f32);
                                for (i, x) in block.iter().enumerate() {
                                    let a = std::f32::consts::TAU * 1000.0 * i as f32 / RATE as f32;
                                    re += x * a.cos();
                                    im += x * a.sin();
                                }
                                if (re * re + im * im).sqrt() / 120.0 > 0.04 {
                                    if block_start - quiet_since > S / 2 { beeps.push(block_start) }
                                    quiet_since = block_start;
                                }
                                block.clear();
                                block_start += S / 200;
                            }
                        }
                    }
                    buf.Unlock()?;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 { break }
            }
        }
    }
    println!("size {}x{}, frames {frames}, video {:.3} s, audio {:.3} s", size.0, size.1, video_end as f64 / 1e7, audio_end as f64 / 1e7);
    println!("flashes {}, beeps {}", flashes.len(), beeps.len());
    let diffs: Vec<i64> = flashes.iter().filter_map(|f| beeps.iter().map(|b| (b - f) / 10_000).min_by_key(|d| d.abs())).collect();
    let worst = diffs.iter().map(|d| d.abs()).max().unwrap_or(i64::MAX);
    println!("beep minus flash, ms: {diffs:?}\nworst {worst} ms");
    let long = expect > 0 && ((video_end - expect).abs() > S / 5 || (audio_end - expect).abs() > S / 5);
    let missing = flashes.is_empty() || flashes.len().abs_diff(beeps.len()) > 1;
    if worst > 100 || long || missing {
        println!("FAIL (sync {}, length {}, signal {})", worst > 100, long, missing);
        std::process::exit(1);
    }
    println!("OK");
    Ok(())
}

// ---------------------------------------------------------------- probe

fn probe() -> Res<()> {
    let shared = Arc::new(Shared::default());
    let settings = Settings::new(
        Monitor::primary()?, CursorCaptureSettings::Default, DrawBorderSettings::Default, SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default, DirtyRegionSettings::Default, ColorFormat::Bgra8, shared.clone(),
    );
    let control = Capture::start_free_threaded(settings).map_err(|e| e.to_string())?;
    let (device, last) = loop {
        if let Some(g) = shared.gpu.lock().unwrap().clone() { break g }
        std::thread::sleep(Duration::from_millis(5));
    };
    let path = std::env::temp_dir().join("fastscreen-probe.mp4");
    let path = path.to_str().unwrap();
    for (w, h) in [(1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160), (4096, 2304), (5120, 1440), (5120, 2880), (64, 64), (128, 96)] {
        for hw in [true, false] {
            let run = || -> Res<i64> {
                let e = Encoder::new(path, &device, w, h, 30, hw)?;
                let began = now();
                for i in 0..30 {
                    while !e.frame(&last, i * S / 30, 30)? { std::thread::sleep(Duration::from_millis(1)) }
                }
                e.sound(&vec![0i16; 96_000], 0)?;
                unsafe { e.writer.Finalize()? };
                Ok((now() - began) / 10_000)
            };
            match run() {
                Ok(ms) => println!("{w}x{h} hw={hw}: ok, 30 frames in {ms} ms"),
                Err(e) => println!("{w}x{h} hw={hw}: {e}"),
            }
        }
    }
    let _ = std::fs::remove_file(path);
    let _ = control.stop();
    Ok(())
}
