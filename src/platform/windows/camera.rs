//! Cameras, read with Media Foundation.

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, HSTRING, PWSTR};

use super::clip::bytes;
use super::encoder::{attributes, load};
use crate::recorder::Res;
use crate::screenshot::Image;

pub const AVAILABLE: bool = true;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// Pictures are small on the screen, larger ones would only cost time.
const ENOUGH: u32 = 480;

pub struct Camera {
    reader: IMFSourceReader,
    source: Option<IMFMediaSource>,
}

/// Turns the camera off from another thread, even while [`Camera::read`] waits for a picture.
pub struct Switch(Option<IMFMediaSource>);

// Media sources can be used from any thread.
unsafe impl Send for Switch {}

impl Switch {
    pub fn off(self) {
        if let Some(s) = self.0 {
            let _ = unsafe { s.Shutdown() };
        }
    }
}

/// Development builds can use a video in place of a camera.
fn pretended() -> Option<String> {
    std::env::var("FASTSCREEN_CAMERA").ok().filter(|_| cfg!(debug_assertions))
}

fn devices() -> Res<Vec<IMFActivate>> {
    load();
    unsafe {
        let wanted = attributes(1)?;
        wanted.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&wanted, &mut list, &mut count)?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let found = (0..count as usize).filter_map(|i| list.add(i).read()).collect();
        CoTaskMemFree(Some(list.cast_const().cast()));
        Ok(found)
    }
}

fn text(device: &IMFActivate, key: &GUID) -> Option<String> {
    unsafe {
        let (mut p, mut n) = (PWSTR::null(), 0);
        device.GetAllocatedString(key, &mut p, &mut n).ok()?;
        let text = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast_const().cast()));
        text
    }
}

fn id(device: &IMFActivate) -> Option<String> {
    text(device, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)
}

/// Connected cameras as (id, name).
pub fn cameras() -> Vec<(String, String)> {
    let found = devices().unwrap_or_default();
    let real = found.iter().filter_map(|d| Some((id(d)?, text(d, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?)));
    real.chain(pretended().map(|p| (p, "Video".into()))).collect()
}

/// Which of the offered sizes and speeds is the best: large and fast enough, but not more.
fn best(offers: &[(u32, u32)]) -> Option<usize> {
    let price = |(h, fps): (u32, u32)| (fps < 24, h < ENOUGH, h.abs_diff(ENOUGH));
    (0..offers.len()).min_by_key(|i| price(offers[*i]))
}

impl Camera {
    /// Returns once the camera is on, which can take seconds.
    pub fn open(wanted: &str) -> Res<Camera> {
        load();
        unsafe {
            let options = attributes(1)?;
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
            let (reader, source) = if pretended().as_deref() == Some(wanted) {
                (MFCreateSourceReaderFromURL(&HSTRING::from(wanted), &options)?, None)
            } else {
                let device = devices()?.into_iter().find(|d| id(d).as_deref() == Some(wanted)).ok_or("the camera is not connected")?;
                let source: IMFMediaSource = device.ActivateObject()?;
                (MFCreateSourceReaderFromMediaSource(&source, &options)?, Some(source))
            };
            let camera = Camera { reader, source };
            let halves = |v: u64| ((v >> 32) as u32, v as u32);
            let types: Vec<_> = (0..).map_while(|i| camera.reader.GetNativeMediaType(VIDEO, i).ok()).collect();
            let offers: Vec<_> = types
                .iter()
                .map(|t| {
                    let (top, bottom) = halves(t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0));
                    (t.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0) as u32, top / bottom.max(1))
                })
                .collect();
            if let Some(i) = best(&offers) {
                camera.reader.SetCurrentMediaType(VIDEO, None, &types[i])?;
            }
            let t = MFCreateMediaType()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            camera.reader.SetCurrentMediaType(VIDEO, None, &t)?;
            Ok(camera)
        }
    }

    pub fn switch(&self) -> Switch {
        Switch(self.source.clone())
    }

    /// Waits for the next picture.
    pub fn read(&mut self) -> Res<Image> {
        loop {
            let (mut flags, mut sample) = (0, None);
            unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))? };
            if let Some(sample) = sample {
                let t = unsafe { self.reader.GetCurrentMediaType(VIDEO)? };
                let size = unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE)? };
                let (w, h) = ((size >> 32) as u32, size as u32);
                let mut bgra = bytes(&sample)?;
                if w == 0 || bgra.len() != (w * h * 4) as usize {
                    return Err(format!("a picture of {w} × {h} has {} bytes", bgra.len()).into());
                }
                // A negative row length means that the last row comes first.
                if unsafe { t.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.is_ok_and(|s| (s as i32) < 0) {
                    bgra = bgra.chunks_exact(w as usize * 4).rev().flatten().copied().collect();
                }
                return Ok(Image { w, h, bgra });
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                return Err("the camera stopped".into());
            }
        }
    }
}

/// Without this, the light of the camera could stay on.
impl Drop for Camera {
    fn drop(&mut self) {
        if let Some(s) = &self.source {
            let _ = unsafe { s.Shutdown() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_format_is_large_and_fast_enough() {
        assert_eq!(best(&[(1080, 30), (480, 30), (720, 30)]), Some(1));
        assert_eq!(best(&[(1080, 30), (480, 10), (720, 30)]), Some(2));
        assert_eq!(best(&[(240, 30), (360, 30)]), Some(1));
        assert_eq!(best(&[]), None);
    }
}
