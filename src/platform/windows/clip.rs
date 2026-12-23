//! Reads finished videos and saves a part of one, with Media Foundation.

use std::path::Path;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, HSTRING};

use super::encoder::{attributes, audio_type, load, pair, video_type};
use crate::clip::Progress;
use crate::mixer::RATE;
use crate::recorder::{Res, VideoConfig};
use crate::screenshot::Image;
use crate::timeline::SECOND;

pub const AVAILABLE: bool = true;

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
const ANY: u32 = MF_SOURCE_READER_ANY_STREAM.0 as u32;
const SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;

/// Reads pictures one after another.
pub struct Reader {
    reader: IMFSourceReader,
    size: (u32, u32),
    fps: u32,
    length: i64,
}

/// One picture, not converted until asked for.
pub struct Shot {
    at: i64,
    size: (u32, u32),
    sample: IMFSample,
}

pub(super) fn bytes(sample: &IMFSample) -> Res<Vec<u8>> {
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut p, None, Some(&mut n))?;
        let bytes = std::slice::from_raw_parts(p, n as usize).to_vec();
        buffer.Unlock()?;
        Ok(bytes)
    }
}

/// Opens the file with pictures of the given kind.
fn open(path: &Path, subtype: &GUID) -> Res<Reader> {
    load();
    unsafe {
        let options = attributes(1)?;
        options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &options)?;
        let native = reader.GetNativeMediaType(VIDEO, 0)?;
        let halves = |v: u64| ((v >> 32) as u32, v as u32);
        let size = halves(native.GetUINT64(&MF_MT_FRAME_SIZE)?);
        let (top, bottom) = halves(native.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(pair(30, 1)));
        let fps = ((f64::from(top) / f64::from(bottom.max(1))).round() as u32).clamp(1, 240);
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        // Decoders round the height up; this asks for the real size.
        t.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.0, size.1))?;
        reader.SetStreamSelection(ALL, false)?;
        reader.SetStreamSelection(VIDEO, true)?;
        reader.SetCurrentMediaType(VIDEO, None, &t)?;
        let length = u64::try_from(&reader.GetPresentationAttribute(SOURCE, &MF_PD_DURATION)?)? as i64;
        Ok(Reader { reader, size, fps, length })
    }
}

impl Reader {
    pub fn open(path: &Path) -> Res<Reader> {
        open(path, &MFVideoFormat_RGB32)
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn length(&self) -> i64 {
        self.length
    }

    pub fn frame_length(&self) -> i64 {
        SECOND / i64::from(self.fps)
    }

    /// The next picture may come from a little earlier.
    pub fn seek(&mut self, at: i64) -> Res<()> {
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at))? };
        Ok(())
    }

    /// `None` at the end.
    pub fn read(&mut self) -> Res<Option<Shot>> {
        loop {
            let (mut flags, mut at, mut sample) = (0, 0, None);
            unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample))? };
            if let Some(sample) = sample {
                return Ok(Some(Shot { at, size: self.size, sample }));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }
}

impl Shot {
    pub fn at(&self) -> i64 {
        self.at
    }

    pub fn image(&self) -> Res<Image> {
        let (w, h) = self.size;
        let bgra = bytes(&self.sample)?;
        if bgra.len() != (w * h * 4) as usize {
            return Err(format!("a picture of {w} × {h} has {} bytes", bgra.len()).into());
        }
        Ok(Image { w, h, bgra })
    }
}

/// Saves the part between two times, encoded again.
pub fn cut(from: &Path, to: &Path, part: (i64, i64), progress: &Progress) -> Res<()> {
    cut_with(from, to, part, progress, true).or_else(|e| if progress.stopped() { Err(e) } else { cut_with(from, to, part, progress, false) })
}

fn cut_with(from: &Path, to: &Path, (start, end): (i64, i64), progress: &Progress, hardware: bool) -> Res<()> {
    let mut source = open(from, &MFVideoFormat_NV12)?;
    // About as many bytes per second as before.
    let before = std::fs::metadata(from)?.len() as f64 * 8.0 * SECOND as f64 / source.length.max(1) as f64;
    let config = VideoConfig { size: source.size, fps: source.fps, bitrate: (before * 1.2).clamp(1e6, 100e6) as u32, audio_bytes: None };
    unsafe {
        let options = attributes(1)?;
        options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware.into())?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(to), None, &options)?;
        let output = video_type(&MFVideoFormat_H264, &config)?;
        output.SetUINT32(&MF_MT_AVG_BITRATE, config.bitrate)?;
        output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        let video = writer.AddStream(&output)?;
        writer.SetInputMediaType(video, &video_type(&MFVideoFormat_NV12, &config)?, None)?;

        let pcm = audio_type(&MFAudioFormat_PCM, RATE as u32 * 4)?;
        pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        let mut audio = None;
        if let Ok(native) = source.reader.GetNativeMediaType(AUDIO, 0) {
            source.reader.SetStreamSelection(AUDIO, true)?;
            source.reader.SetCurrentMediaType(AUDIO, None, &pcm)?;
            let rate = native.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(16_000);
            // The encoder takes only these.
            let rate = [12_000, 16_000, 20_000, 24_000].into_iter().find(|r| *r >= rate).unwrap_or(24_000);
            let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, rate)?)?;
            writer.SetInputMediaType(stream, &pcm, None)?;
            audio = Some(stream);
        }
        source.seek(start)?;
        writer.BeginWriting()?;
        let (mut video_done, mut audio_done) = (false, audio.is_none());
        // Waits here until the next picture says how long it was shown.
        let mut held: Option<(i64, IMFSample)> = None;
        // Times in files are rounded, so a neighbour can seem to belong to the part for a moment.
        let moment = source.frame_length() / 4;
        let mut written = false;
        while !(video_done && audio_done) {
            if progress.stopped() {
                return Err("stopped".into());
            }
            let (mut index, mut flags, mut at, mut sample) = (0, 0, 0, None);
            source.reader.ReadSample(ANY, 0, Some(&mut index), Some(&mut flags), Some(&mut at), Some(&mut sample))?;
            let native = source.reader.GetCurrentMediaType(index)?;
            let is_video = native.GetGUID(&MF_MT_MAJOR_TYPE)? == MFMediaType_Video;
            let ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || at >= end;
            if is_video {
                let mut put = |held: &mut Option<(i64, IMFSample)>, until: i64| -> Res<()> {
                    if let Some((at, s)) = held.take()
                        && until - at.max(start) > moment
                    {
                        // Nothing may be missing at the beginning.
                        let at = if written { at } else { start };
                        written = true;
                        s.SetSampleTime(at - start)?;
                        s.SetSampleDuration(until - at)?;
                        writer.WriteSample(video, &s)?;
                    }
                    Ok(())
                };
                if ended && !video_done {
                    let last = held.as_ref().map_or(end, |(at, s)| end.min(*at + s.GetSampleDuration().unwrap_or(0).max(1)));
                    put(&mut held, last)?;
                    video_done = true;
                    // Otherwise the writer waits for more of it and stops taking the sound.
                    writer.NotifyEndOfSegment(video)?;
                    source.reader.SetStreamSelection(index, false)?;
                } else if let Some(s) = sample {
                    put(&mut held, at)?;
                    held = Some((at, s));
                    progress.set((at - start) as f32 / (end - start) as f32);
                }
            } else if let Some(stream) = audio {
                if let Some(s) = sample.filter(|_| !audio_done && at < end) {
                    let all = bytes(&s)?;
                    let position = |t: i64| ((t - at).max(0) * RATE / SECOND * 4).min(all.len() as i64) as usize;
                    let part = &all[position(start)..position(end)];
                    if !part.is_empty() {
                        let buffer = MFCreateMemoryBuffer(part.len() as u32)?;
                        let mut p = std::ptr::null_mut();
                        buffer.Lock(&mut p, None, None)?;
                        std::ptr::copy_nonoverlapping(part.as_ptr(), p, part.len());
                        buffer.Unlock()?;
                        buffer.SetCurrentLength(part.len() as u32)?;
                        let out = MFCreateSample()?;
                        out.AddBuffer(&buffer)?;
                        out.SetSampleTime(at.max(start) - start)?;
                        out.SetSampleDuration(part.len() as i64 / 4 * SECOND / RATE)?;
                        writer.WriteSample(stream, &out)?;
                    }
                }
                if ended && !audio_done {
                    audio_done = true;
                    writer.NotifyEndOfSegment(stream)?;
                    source.reader.SetStreamSelection(index, false)?;
                }
            }
        }
        if !written {
            return Err("there is no picture in this part".into());
        }
        writer.Finalize()?;
    }
    Ok(())
}
