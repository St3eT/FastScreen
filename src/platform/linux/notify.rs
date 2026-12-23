//! Notifications.

use crate::log::log;
use crate::platform::Event;
use crate::platform::shell::send;

pub fn notify(title: &str, body: &str) {
    let mut n = notify_rust::Notification::new();
    n.appname("FastScreen").summary(title).body(body).action("default", "Open");
    std::thread::spawn(move || match n.show() {
        Ok(shown) => shown.wait_for_action(|action| {
            if action == "default" {
                send(Event::NotificationClicked);
            }
        }),
        Err(e) => log(&format!("notification: {e}")),
    });
}
