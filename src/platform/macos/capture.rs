//! Pictures and sound from ScreenCaptureKit.

use std::sync::mpsc::channel;
use std::time::Duration;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol};
use objc2_screen_capture_kit::{SCContentFilter, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamOutput, SCStreamOutputType};

use crate::recorder::Res;

/// Gives a system object to another thread.
pub struct Carry<T>(pub T);

// Only used for objects that Apple allows on any thread.
unsafe impl<T> Send for Carry<T> {}
unsafe impl<T> Sync for Carry<T> {}

/// Called on a thread of the system.
pub trait Receiver: Send + Sync {
    fn sample(&self, buffer: &CMSampleBuffer);
    fn ended(&self, reason: String);
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "FastScreenOutput"]
    #[ivars = Box<dyn Receiver>]
    struct Output;

    unsafe impl NSObjectProtocol for Output {}

    unsafe impl SCStreamOutput for Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _: &SCStream, buffer: &CMSampleBuffer, _: SCStreamOutputType) {
            self.ivars().sample(buffer);
        }
    }

    unsafe impl SCStreamDelegate for Output {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _: &SCStream, error: &NSError) {
            self.ivars().ended(error.localizedDescription().to_string());
        }
    }
);

impl Output {
    fn new(receiver: Box<dyn Receiver>) -> Retained<Output> {
        let this = Output::alloc().set_ivars(receiver);
        unsafe { msg_send![super(this), init] }
    }
}

fn message(e: *mut NSError) -> Option<String> {
    unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string())
}

const PATIENCE: Duration = Duration::from_secs(30);

fn content() -> Res<Retained<SCShareableContent>> {
    let (tx, rx) = channel();
    let done = RcBlock::new(move |content: *mut SCShareableContent, e: *mut NSError| {
        let content = unsafe { Retained::retain(content) };
        let _ = tx.send(content.map(Carry).ok_or_else(|| message(e).unwrap_or_default()));
    });
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&done) };
    Ok(rx.recv_timeout(PATIENCE)??.0)
}

/// Captures until dropped.
pub struct Stream {
    stream: Retained<SCStream>,
    _output: Retained<Output>,
}

impl Stream {
    /// `monitor` is `None` when only sound is wanted.
    pub fn start(monitor: Option<isize>, settings: &SCStreamConfiguration, kind: SCStreamOutputType, receiver: Box<dyn Receiver>) -> Res<Stream> {
        unsafe {
            let content = content()?;
            let displays = content.displays();
            let display = displays.iter().find(|d| monitor.is_none_or(|m| d.displayID() as isize == m)).ok_or("the monitor is gone")?;
            // Our own frame and panel do not belong in the video.
            let own = content.applications().iter().filter(|a| a.processID() as u32 == std::process::id()).collect::<Vec<_>>();
            let own = NSArray::from_retained_slice(&own);
            let filter = SCContentFilter::initWithDisplay_excludingApplications_exceptingWindows(SCContentFilter::alloc(), &display, &own, &NSArray::new());
            let output = Output::new(receiver);
            let stream = SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, settings, Some(ProtocolObject::from_ref(&*output)));
            let queue = DispatchQueue::new("io.github.st3et.fastscreen.capture", None);
            stream.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*output), kind, Some(&queue)).map_err(|e| e.localizedDescription().to_string())?;
            let (tx, rx) = channel();
            let done = RcBlock::new(move |e: *mut NSError| {
                let _ = tx.send(message(e));
            });
            stream.startCaptureWithCompletionHandler(Some(&done));
            match rx.recv_timeout(PATIENCE)? {
                Some(reason) => Err(reason.into()),
                None => Ok(Stream { stream, _output: output }),
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let (tx, rx) = channel();
        let done = RcBlock::new(move |_: *mut NSError| {
            let _ = tx.send(());
        });
        unsafe { self.stream.stopCaptureWithCompletionHandler(Some(&done)) };
        let _ = rx.recv_timeout(Duration::from_secs(3));
    }
}
