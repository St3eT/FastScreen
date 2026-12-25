//! Writes H.264 and AAC into an MP4 file with the encoder of macOS.

use std::path::Path;
use std::ptr::{NonNull, null, null_mut};
use std::sync::mpsc::channel;
use std::thread::sleep;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::{AnyThread, Message};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_av_foundation::*;
use objc2_avf_audio::*;
use objc2_core_audio_types::{AudioStreamBasicDescription, kAudioFormatLinearPCM, kAudioFormatMPEG4AAC};
use objc2_core_foundation::{CFRetained, kCFAllocatorDefault};
use objc2_core_media::*;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use super::video::{Picture, Source};
use crate::mixer::RATE;
use crate::recorder::{Res, VideoConfig};
use crate::timeline::SECOND;

pub fn load() {}

pub struct Encoder {
    writer: Retained<AVAssetWriter>,
    video: Retained<AVAssetWriterInput>,
    pictures: Retained<AVAssetWriterInputPixelBufferAdaptor>,
    sound: Option<(Retained<AVAssetWriterInput>, CFRetained<CMAudioFormatDescription>)>,
}

type Settings = NSDictionary<NSString, AnyObject>;

fn settings(values: &[(Option<&'static NSString>, Retained<AnyObject>)]) -> Res<Retained<Settings>> {
    let keys = values.iter().map(|(k, _)| k.ok_or("missing in this macOS")).collect::<Result<Vec<_>, _>>()?;
    let values: Vec<&AnyObject> = values.iter().map(|(_, v)| &**v).collect();
    Ok(NSDictionary::from_slices(&keys, &values))
}

fn number(n: u32) -> Retained<AnyObject> {
    NSNumber::new_u32(n).into()
}

fn time(at: i64) -> CMTime {
    unsafe { CMTime::new(at, SECOND as i32) }
}

/// 16-bit stereo.
fn pcm_format() -> Res<CFRetained<CMAudioFormatDescription>> {
    const SIGNED_PACKED: u32 = 4 | 8;
    let f = AudioStreamBasicDescription {
        mSampleRate: RATE as f64,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: SIGNED_PACKED,
        mBytesPerPacket: 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4,
        mChannelsPerFrame: 2,
        mBitsPerChannel: 16,
        mReserved: 0,
    };
    let mut out = null();
    let status = unsafe { CMAudioFormatDescriptionCreate(kCFAllocatorDefault, NonNull::from(&f), 0, null(), 0, null(), None, NonNull::from(&mut out)) };
    created(status, out.cast_mut())
}

fn created<T: objc2_core_foundation::Type>(status: i32, object: *mut T) -> Res<CFRetained<T>> {
    match NonNull::new(object) {
        Some(o) if status == 0 => Ok(unsafe { CFRetained::from_raw(o) }),
        _ => Err(format!("sound error {status}").into()),
    }
}

impl Encoder {
    pub fn create(path: &Path, config: &VideoConfig, _: &Source) -> Res<Encoder> {
        // The writer refuses a file that exists.
        let _ = std::fs::remove_file(path);
        unsafe {
            let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or("unreadable path")?));
            let kind = AVFileTypeMPEG4.ok_or("no MP4 in this macOS")?;
            let writer = AVAssetWriter::assetWriterWithURL_fileType_error(&url, kind).map_err(|e| e.localizedDescription().to_string())?;
            // A crash loses only the last part.
            if let Some((n, d)) = std::env::var("FRAGMENT").ok().and_then(|v| v.split_once('/').map(|(n, d)| (n.parse().unwrap(), d.parse().unwrap()))) {
                writer.setMovieFragmentInterval(CMTime::new(n, d));
            }
            let quality = settings(&[(AVVideoAverageBitRateKey, number(config.bitrate)), (AVVideoMaxKeyFrameIntervalKey, number(config.fps * 4))])?;
            let codec = AVVideoCodecTypeH264.ok_or("no H.264 in this macOS")?;
            let look = settings(&[
                (AVVideoCodecKey, codec.retain().into()),
                (AVVideoWidthKey, number(config.size.0)),
                (AVVideoHeightKey, number(config.size.1)),
                (AVVideoCompressionPropertiesKey, quality.into()),
            ])?;
            let video = Self::input(&writer, AVMediaTypeVideo, &look)?;
            let pictures =
                AVAssetWriterInputPixelBufferAdaptor::initWithAssetWriterInput_sourcePixelBufferAttributes(AVAssetWriterInputPixelBufferAdaptor::alloc(), &video, None);
            let sound = match config.audio_bytes {
                Some(bytes) => {
                    let look = settings(&[
                        (AVFormatIDKey, number(kAudioFormatMPEG4AAC)),
                        (AVSampleRateKey, number(RATE as u32)),
                        (AVNumberOfChannelsKey, number(2)),
                        (AVEncoderBitRateKey, number(bytes * 8)),
                    ])?;
                    Some((Self::input(&writer, AVMediaTypeAudio, &look)?, pcm_format()?))
                }
                None => None,
            };
            let encoder = Encoder { writer, video, pictures, sound };
            if !encoder.writer.startWriting() {
                return Err(encoder.complaint().into());
            }
            encoder.writer.startSessionAtSourceTime(time(0));
            Ok(encoder)
        }
    }

    unsafe fn input(writer: &AVAssetWriter, kind: Option<&'static AVMediaType>, look: &Settings) -> Res<Retained<AVAssetWriterInput>> {
        unsafe {
            let input = AVAssetWriterInput::assetWriterInputWithMediaType_outputSettings(kind.ok_or("missing in this macOS")?, Some(look));
            input.setExpectsMediaDataInRealTime(true);
            if !writer.canAddInput(&input) {
                return Err("the encoder refused the settings".into());
            }
            writer.addInput(&input);
            Ok(input)
        }
    }

    fn complaint(&self) -> String {
        unsafe { self.writer.error() }.map_or_else(|| "the encoder stopped".into(), |e| format!("{e:?} {:?}", e.userInfo()))
    }

    fn done(&self, ok: bool) -> Res<()> {
        if ok { Ok(()) } else { Err(self.complaint().into()) }
    }

    pub fn write_frame(&self, picture: &Picture, at: i64) -> Res<()> {
        unsafe {
            // A busy encoder misses a picture, but never stops the recording.
            if !self.video.isReadyForMoreMediaData() {
                return self.done(self.writer.status() == AVAssetWriterStatus::Writing);
            }
            self.done(self.pictures.appendPixelBuffer_withPresentationTime(picture, time(at)))
        }
    }

    pub fn write_sound(&self, pcm: &[i16], at: i64) -> Res<()> {
        let Some((input, format)) = &self.sound else { return Ok(()) };
        if pcm.is_empty() {
            return Ok(());
        }
        let length = size_of_val(pcm);
        unsafe {
            let mut block = null_mut();
            let status = CMBlockBuffer::create_with_memory_block(
                None,
                null_mut(),
                length,
                kCFAllocatorDefault,
                null(),
                0,
                length,
                kCMBlockBufferAssureMemoryNowFlag,
                NonNull::from(&mut block),
            );
            let block = created(status, block)?;
            CMBlockBuffer::replace_data_bytes(NonNull::from(pcm).cast(), &block, 0, length);
            let mut buffer = null_mut();
            let status = CMAudioSampleBufferCreateReadyWithPacketDescriptions(None, &block, format, pcm.len() as isize / 2, time(at), null(), NonNull::from(&mut buffer));
            let buffer = created(status, buffer)?;
            let began = Instant::now();
            while !input.isReadyForMoreMediaData() && began.elapsed() < Duration::from_secs(2) {
                self.done(self.writer.status() == AVAssetWriterStatus::Writing)?;
                sleep(Duration::from_millis(1));
            }
            self.done(input.appendSampleBuffer(&buffer))
        }
    }

    pub fn finish(self) -> Res<()> {
        unsafe {
            self.video.markAsFinished();
            if let Some((input, _)) = &self.sound {
                input.markAsFinished();
            }
            let (tx, rx) = channel();
            let done = RcBlock::new(move || {
                let _ = tx.send(());
            });
            self.writer.finishWritingWithCompletionHandler(&done);
            let _ = rx.recv_timeout(Duration::from_secs(60));
            self.done(self.writer.status() == AVAssetWriterStatus::Completed)
        }
    }
}
