//! Notifications.

use std::cell::RefCell;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::*;

use crate::log::log;
use crate::platform::Event;
use crate::platform::shell::send;

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "FastScreenNotifications"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn shown(&self, _: &UNUserNotificationCenter, _: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
            done.call((UNNotificationPresentationOptions::Banner,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(&self, _: &UNUserNotificationCenter, _: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            send(Event::NotificationClicked);
            done.call(());
        }
    }
);

thread_local! {
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

pub fn notify(title: &str, body: &str) {
    // The system ends programs that try it outside an application.
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        log(&format!("notification: {title}: {body}"));
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    DELEGATE.with_borrow_mut(|d| {
        let d = d.get_or_insert_with(|| {
            let allowed = RcBlock::new(|_: Bool, _: *mut NSError| {});
            center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &allowed);
            unsafe { msg_send![Delegate::alloc(), init] }
        });
        center.setDelegate(Some(ProtocolObject::from_ref(&**d)));
    });
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    // The same name replaces the previous one.
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str("fastscreen"), &content, None);
    center.addNotificationRequest_withCompletionHandler(&request, None);
}
