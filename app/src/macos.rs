//! macOS only: CEF needs an NSApplication that implements `CefAppProtocol`.

use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObjectProtocol};
use objc2::{ClassType, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::NSApplication;
use std::cell::Cell;

pub struct Ivars {
    handling_send_event: Cell<Bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[ivars = Ivars]
    pub struct ViewportApplication;

    unsafe impl CrAppProtocol for ViewportApplication {
        #[unsafe(method(isHandlingSendEvent))]
        fn is_handling_send_event(&self) -> Bool {
            self.ivars().handling_send_event.get()
        }
    }

    unsafe impl CrAppControlProtocol for ViewportApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        fn set_handling_send_event(&self, handling: Bool) {
            self.ivars().handling_send_event.set(handling);
        }
    }

    unsafe impl CefAppProtocol for ViewportApplication {}
    unsafe impl NSObjectProtocol for ViewportApplication {}
);

/// Creates the shared application instance (only in the browser process).
pub fn init_application() {
    if std::env::args().any(|a| a.starts_with("--type=")) {
        return;
    }
    let Some(_mtm) = MainThreadMarker::new() else { return };
    let _: Retained<NSApplication> = unsafe { msg_send![ViewportApplication::class(), sharedApplication] };
}
