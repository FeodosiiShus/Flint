//! Makes the window of a page and keeps it until it is closed.

use std::{cell::RefCell, rc::Rc};

use objc2::{MainThreadOnly as _, rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization as _, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSBackingStoreType, NSColor, NSView, NSWindow, NSWindowStyleMask,
    NSWindowTabbingMode,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKFrameInfo, WKWebView};

use super::{Delegate, Window};
use crate::sandbox::Protections;

pub struct PageSettings {
    pub title: String,
    /// What the web view loads, from `sandbox::document`.
    pub document: String,
    pub dark: bool,
    /// Red, green and blue of the theme, shown until the page has painted.
    pub background: [f64; 3],
    pub size: (f64, f64),
    pub protections: Protections,
}

#[derive(Clone)]
pub struct PageWindow {
    window: Retained<Window>,
    delegate: Retained<Delegate>,
}

thread_local! {
    static OPEN: RefCell<Vec<PageWindow>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn forget(delegate: &Delegate) {
    let closed: Vec<PageWindow> = OPEN.with_borrow_mut(|open| {
        open.extract_if(.., |page| std::ptr::eq(&*page.delegate, delegate))
            .collect()
    });
    // Dropped out here, as letting go of a window can call back into this module.
    drop(closed);
}

/// Opens a window for `settings`. `on_ask` takes the place of the menu about a clicked link.
pub fn open(
    settings: PageSettings,
    on_ask: Option<Rc<dyn Fn(String)>>,
    mtm: MainThreadMarker,
) -> PageWindow {
    let frame = NSRect::new(
        NSPoint::new(0., 0.),
        NSSize::new(settings.size.0, settings.size.1),
    );
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    // SAFETY: a new window with a valid frame, made on the main thread.
    let window: Retained<Window> = unsafe {
        objc2::msg_send![
            Window::alloc(mtm),
            initWithContentRect: frame,
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false,
        ]
    };
    // SAFETY: the registry owns the window, so closing must not release it too.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(&settings.title));
    window.setTabbingMode(NSWindowTabbingMode::Disallowed);
    // SAFETY: constants of AppKit.
    let appearance = unsafe {
        if settings.dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    window.setAppearance(NSAppearance::appearanceNamed(appearance).as_deref());
    let [red, green, blue] = settings.background;
    window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
        red, green, blue, 1.,
    )));
    window.setContentView(Some(&NSView::initWithFrame(NSView::alloc(mtm), frame)));
    window.center();

    let delegate = Delegate::new(window.clone(), settings, on_ask, mtm);
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let page = PageWindow { window, delegate };
    OPEN.with_borrow_mut(|open| open.push(page.clone()));
    page.window.makeKeyAndOrderFront(None);
    NSApplication::sharedApplication(mtm).activate();
    page.delegate.prepare();
    page
}

impl PageWindow {
    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    /// The web view, once the rules for its loads are in place.
    pub fn web_view(&self) -> Option<Retained<WKWebView>> {
        self.delegate.web_view()
    }

    /// The frame the page runs in, once it was asked for.
    pub fn page_frame(&self) -> Option<Retained<WKFrameInfo>> {
        self.delegate.page_frame()
    }

    /// As if the user had just pressed something in the page.
    pub fn note_click(&self) {
        self.delegate.note_click();
    }

    pub fn is_open() -> usize {
        OPEN.with_borrow(Vec::len)
    }
}
