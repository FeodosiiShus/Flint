//! The window of a page: AppKit and the system's web view. Nothing here knows of GPUI, so the
//! tests drive it with AppKit alone.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use objc2::{DefinedClass as _, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSWindow};

mod delegate;
mod open;
mod web_view;

pub use delegate::Delegate;
pub use open::{PageSettings, PageWindow, open};
pub(crate) use web_view::can_isolate;

const ESCAPE_KEY: u16 = 53;
/// How long after a press a link that is followed counts as pressed by the user.
const CLICK_PATIENCE: Duration = Duration::from_secs(1);

define_class!(
    // SAFETY: NSWindow allows subclasses, and this one has no Drop.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "FlintPageWindow"]
    #[ivars = Rc<Cell<Option<Instant>>>]
    pub struct Window;

    impl Window {
        // Every press passes through here, which says when the user last pressed something.
        // Escape is taken before the page sees it, so that a page cannot keep the window open.
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if matches!(
                event.r#type(),
                NSEventType::LeftMouseUp | NSEventType::KeyDown
            ) {
                self.ivars().set(Some(Instant::now()));
            }
            let is_escape = event.r#type() == NSEventType::KeyDown
                && event.keyCode() == ESCAPE_KEY;
            if is_escape {
                self.close();
            } else {
                // SAFETY: the superclass method takes the same event.
                unsafe { msg_send![super(self), sendEvent: event] }
            }
        }

        // The menu bar belongs to Flint's own windows, so the keys of this one are its own.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            match self.shortcut(event) {
                Some(taken) => taken,
                // SAFETY: the superclass method takes the same event.
                None => unsafe { msg_send![super(self), performKeyEquivalent: event] },
            }
        }
    }
);

impl Window {
    /// Whether one of the window's own keys was taken, or `None` if it is none of them.
    fn shortcut(&self, event: &NSEvent) -> Option<bool> {
        let held = event.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
        if held != NSEventModifierFlags::Command {
            return None;
        }
        match event.charactersIgnoringModifiers()?.to_string().as_str() {
            "w" => {
                self.close();
                Some(true)
            }
            "c" => Some(self.send_to_page(sel!(copy:))),
            "a" => Some(self.send_to_page(sel!(selectAll:))),
            _ => None,
        }
    }

    fn send_to_page(&self, action: objc2::runtime::Sel) -> bool {
        let Some(responder) = self.firstResponder() else {
            return false;
        };
        // SAFETY: both actions take a sender, which may be nil.
        unsafe { responder.tryToPerform_with(action, None) }
    }
}
