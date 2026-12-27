//! Writes H.264 video and AAC sound with the encoder built into Windows.

use std::mem::ManuallyDrop;
use std::path::Path;
use std::sync::Once;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_RATIONAL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{GUID, HSTRING, Interface, PCWSTR};

use super::video::{Source, size};
use crate::geometry::{Rect, letterbox};
use crate::mixer::RATE;
use crate::recorder::{Res, VideoConfig};
use crate::timeline::SECOND;

pub struct Encoder {
    writer: IMFSinkWriter,
    video: u32,
    audio: Option<u32>,
    frame_length: i64,
    frames: IMFVideoSampleAllocatorEx,
    converter: Converter,
}

/// Scales if needed and turns BGRA into NV12 on the GPU.
struct Converter {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    size: (u32, u32),
}

pub(super) fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

pub(super) fn attributes(size: u32) -> Res<IMFAttributes> {
    let mut a = None;
    unsafe { MFCreateAttributes(&mut a, size)? };
    a.ok_or_else(|| "no attributes".into())
}

pub(super) fn video_type(subtype: &GUID, c: &VideoConfig) -> Res<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(c.size.0, c.size.1))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pair(c.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

pub(super) fn audio_type(subtype: &GUID, bytes_per_second: u32) -> Res<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE as u32)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
        Ok(t)
    }
}

impl Encoder {
    /// Uses the graphics card and falls back to the processor.
    pub fn create(path: &Path, config: &VideoConfig, source: &Source) -> Res<Self> {
        Self::open(Some(path), config, &source.device, true).or_else(|_| Self::open(Some(path), config, &source.device, false))
    }

    /// Without a path the video would stay in memory.
    fn open(path: Option<&Path>, c: &VideoConfig, device: &ID3D11Device, hardware: bool) -> Res<Self> {
        unsafe {
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or("no device manager")?;
            manager.ResetDevice(device, token)?;

            let options = attributes(3)?;
            // In fragments, so that a crash loses only the last one.
            options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_FMPEG4)?;
            options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware.into())?;
            if hardware {
                options.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;
            }
            let writer = match path {
                Some(path) => MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &options)?,
                None => {
                    let memory = SHCreateMemStream(None).ok_or("no memory")?;
                    MFCreateSinkWriterFromURL(PCWSTR::null(), &MFCreateMFByteStreamOnStream(&memory)?, &options)?
                }
            };

            let output = video_type(&MFVideoFormat_H264, c)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, c.bitrate)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video = writer.AddStream(&output)?;
            let input = video_type(&MFVideoFormat_NV12, c)?;
            writer.SetInputMediaType(video, &input, None)?;

            let audio = match c.audio_bytes {
                Some(bytes) => {
                    let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, bytes)?)?;
                    let pcm = audio_type(&MFAudioFormat_PCM, RATE as u32 * 4)?;
                    pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                    writer.SetInputMediaType(stream, &pcm, None)?;
                    Some(stream)
                }
                None => None,
            };
            writer.BeginWriting()?;

            let mut raw = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut raw)?;
            let frames = IMFVideoSampleAllocatorEx::from_raw(raw);
            frames.SetDirectXManager(&manager)?;
            let usage = attributes(1)?;
            usage.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
            frames.InitializeSampleAllocatorEx(4, 12, &usage, &input)?;

            Ok(Self { writer, video, audio, frame_length: SECOND / i64::from(c.fps), frames, converter: Converter::new(device, c)? })
        }
    }

    /// When every buffer is still being encoded, the frame is left out.
    pub fn write_frame(&self, picture: &ID3D11Texture2D, at: i64) -> Res<()> {
        unsafe {
            let sample = match self.frames.AllocateSample() {
                Ok(s) => s,
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(()),
                Err(e) => return Err(e.into()),
            };
            let buffer = sample.GetBufferByIndex(0)?;
            let surface: IMFDXGIBuffer = buffer.cast()?;
            let mut raw = std::ptr::null_mut();
            surface.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            let target = ID3D11Texture2D::from_raw(raw);
            self.converter.convert(picture, &target, surface.GetSubresourceIndex()?)?;
            buffer.SetCurrentLength(buffer.GetMaxLength()?)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(self.frame_length)?;
            self.writer.WriteSample(self.video, &sample)?;
        }
        Ok(())
    }

    /// Interleaved 16-bit stereo.
    pub fn write_sound(&self, pcm: &[i16], at: i64) -> Res<()> {
        let Some(stream) = self.audio.filter(|_| !pcm.is_empty()) else { return Ok(()) };
        unsafe {
            let bytes = size_of_val(pcm);
            let buffer = MFCreateMemoryBuffer(bytes as u32)?;
            let mut p = std::ptr::null_mut();
            buffer.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), p, bytes);
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(pcm.len() as i64 / 2 * SECOND / RATE)?;
            self.writer.WriteSample(stream, &sample)?;
        }
        Ok(())
    }

    pub fn finish(self) -> Res<()> {
        unsafe { self.writer.Finalize()? };
        Ok(())
    }
}

impl Converter {
    fn new(device: &ID3D11Device, c: &VideoConfig) -> Res<Self> {
        unsafe {
            let context: ID3D11VideoContext = device.GetImmediateContext()?.cast()?;
            let device: ID3D11VideoDevice = device.cast()?;
            let rate = DXGI_RATIONAL { Numerator: c.fps, Denominator: 1 };
            // The input size here is only a hint; the real one comes from the texture.
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: c.size.0,
                InputHeight: c.size.1,
                OutputFrameRate: rate,
                OutputWidth: c.size.0,
                OutputHeight: c.size.1,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            };
            let enumerator = device.CreateVideoProcessorEnumerator(&desc)?;
            let processor = device.CreateVideoProcessor(&enumerator, 0)?;
            // Full-range RGB in, BT.709 with the usual 16-235 range out.
            let rgb = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 };
            let bt709 = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 };
            context.VideoProcessorSetStreamColorSpace(&processor, 0, &rgb);
            context.VideoProcessorSetOutputColorSpace(&processor, &bt709);
            // No "enhancements" from the graphics driver.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            // Black around a picture of another shape.
            let black = D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { YCbCr: D3D11_VIDEO_COLOR_YCbCrA { Y: 16.0 / 255.0, Cb: 0.5, Cr: 0.5, A: 1.0 } } };
            context.VideoProcessorSetOutputBackgroundColor(&processor, true, &black);
            Ok(Self { device, context, enumerator, processor, size: c.size })
        }
    }

    fn convert(&self, from: &ID3D11Texture2D, to: &ID3D11Texture2D, slice: u32) -> Res<()> {
        unsafe {
            let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            let mut input = None;
            self.device.CreateVideoProcessorInputView(from, &self.enumerator, &desc, Some(&mut input))?;
            let mut desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            if slice > 0 {
                desc.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2DARRAY;
                desc.Anonymous.Texture2DArray = D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 };
            }
            let mut output = None;
            self.device.CreateVideoProcessorOutputView(to, &self.enumerator, &desc, Some(&mut output))?;
            let output = output.ok_or("no output view")?;
            // A recorded window can change its size.
            let (source, place) = letterbox(size(from), self.size);
            let rect = |r: Rect| RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
            self.context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&rect(source)));
            self.context.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&rect(place)));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(input), ..Default::default() };
            let done = self.context.VideoProcessorBlt(&self.processor, &output, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done?;
        }
        Ok(())
    }
}

/// Keeps the drivers of the graphics card loaded until dropped, so that a
/// recording starts sooner.
pub struct Warm(#[expect(dead_code, reason = "closes when dropped")] Sender<()>);

/// Loads them in the background.
pub fn warm() -> Warm {
    let (open, closed) = channel::<()>();
    std::thread::spawn(move || {
        // The selection is drawn first.
        if closed.recv_timeout(Duration::from_millis(150)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            let device = rehearse();
            let _ = closed.recv();
            drop(device);
        }
    });
    Warm(open)
}

/// Opens an encoder for nothing. The first one takes the longest.
fn rehearse() -> Res<ID3D11Device> {
    load();
    let mut device = None;
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&levels), D3D11_SDK_VERSION, Some(&mut device), None, None)? };
    let device = device.ok_or("no device")?;
    let _ = unsafe { device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
    let config = VideoConfig { size: (640, 480), fps: 30, bitrate: 1_000_000, audio_bytes: Some(16_000) };
    drop(Encoder::open(None, &config, &device, true));
    Ok(device)
}

/// Loads COM and Media Foundation once for the whole process. Unloading them
/// between recordings crashes the next one, because threads owned by the
/// encoder and capture outlive the recording for a moment.
pub fn load() {
    static LOADED: Once = Once::new();
    LOADED.call_once(|| unsafe {
        let _ = CoIncrementMTAUsage();
        let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    });
}
