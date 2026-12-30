//! Answers what the web view and its window ask: what may load, and what ends with the window.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use block2::{DynBlock, RcBlock};
use objc2::{
    DefinedClass as _, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSEvent, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString,
    NSWindowDelegate, NSWorkspace,
};
use objc2_foundation::{
    MainThreadMarker, NSError, NSNotification, NSObject, NSObjectProtocol, NSString, NSURL,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKFrameInfo, WKMediaCaptureType, WKNavigation,
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType,
    WKPermissionDecision, WKSecurityOrigin, WKUIDelegate, WKWebView, WKWebViewConfiguration,
    WKWindowFeatures,
};

use super::{CLICK_PATIENCE, PageSettings, Window, open::forget, web_view};
use crate::sandbox::{CONTENT_RULES, Frame, Navigation, Verdict, shown_address};

/// How long a page that has not finished loading stays out of sight.
const REVEAL_AFTER_SECONDS: f64 = 1.;

pub struct State {
    window: Retained<Window>,
    settings: PageSettings,
    view: RefCell<Option<Retained<WKWebView>>>,
    navigation: RefCell<Navigation>,
    page_frame: RefCell<Option<Retained<WKFrameInfo>>>,
    clicked_at: Rc<Cell<Option<Instant>>>,
    is_closed: Cell<bool>,
    on_ask: Option<Rc<dyn Fn(String)>>,
}

define_class!(
    // SAFETY: NSObject allows subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FlintPageDelegate"]
    #[ivars = State]
    pub struct Delegate;

    // SAFETY: NSObjectProtocol has no requirements of its own.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the signatures are those of the protocol.
    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.close();
        }
    }

    // SAFETY: the signatures are those of the protocol.
    unsafe impl WKNavigationDelegate for Delegate {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _web_view: &WKWebView,
            action: &WKNavigationAction,
            decision_handler: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let policy = if self.allows(action) {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            };
            decision_handler.call((policy,));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.reveal();
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn process_ended(&self, _web_view: &WKWebView) {
            self.ivars()
                .window
                .setTitle(&NSString::from_str("The page crashed"));
        }
    }

    // SAFETY: the signatures are those of the protocol.
    unsafe impl WKUIDelegate for Delegate {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web_view: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            None
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media_capture(
            &self,
            _web_view: &WKWebView,
            _origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            _type: WKMediaCaptureType,
            decision_handler: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            decision_handler.call((WKPermissionDecision::Deny,));
        }
    }

    impl Delegate {
        #[unsafe(method(reveal))]
        fn reveal_later(&self) {
            self.reveal();
        }

        #[unsafe(method(forget))]
        fn forget_later(&self) {
            forget(self);
        }

        #[unsafe(method(askAboutLink:))]
        fn ask_about_link(&self, url: &NSString) {
            self.show_link_menu(url);
        }

        #[unsafe(method(openLink:))]
        fn open_link(&self, item: &NSMenuItem) {
            if let Some(url) = item_url(item)
                && let Some(url) = NSURL::URLWithString(&url)
            {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        #[unsafe(method(copyLink:))]
        fn copy_link(&self, item: &NSMenuItem) {
            if let Some(url) = item_url(item) {
                let pasteboard = NSPasteboard::generalPasteboard();
                pasteboard.clearContents();
                // SAFETY: a constant of AppKit.
                let kind = unsafe { NSPasteboardTypeString };
                pasteboard.setString_forType(&url, kind);
            }
        }
    }
);

fn item_url(item: &NSMenuItem) -> Option<Retained<NSString>> {
    item.representedObject()?.downcast::<NSString>().ok()
}

impl Delegate {
    pub(super) fn new(
        window: Retained<Window>,
        settings: PageSettings,
        on_ask: Option<Rc<dyn Fn(String)>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            window,
            settings,
            view: RefCell::new(None),
            navigation: RefCell::new(Navigation::default()),
            page_frame: RefCell::new(None),
            clicked_at: Rc::default(),
            is_closed: Cell::new(false),
            on_ask,
        });
        // SAFETY: the initializer of NSObject.
        unsafe { msg_send![super(this), init] }
    }

    pub(super) fn web_view(&self) -> Option<Retained<WKWebView>> {
        self.ivars().view.borrow().clone()
    }

    pub(super) fn page_frame(&self) -> Option<Retained<WKFrameInfo>> {
        self.ivars().page_frame.borrow().clone()
    }

    pub(super) fn note_click(&self) {
        self.ivars().clicked_at.set(Some(Instant::now()));
    }

    /// Loads the page once the rules for its loads are compiled, and never without them.
    pub(super) fn prepare(&self) {
        if !self.ivars().settings.protections.content_rules {
            self.load(None);
            return;
        }
        let this = self.retain_self();
        let done = RcBlock::new(move |rules: *mut WKContentRuleList, error: *mut NSError| {
            // SAFETY: WebKit passes either a rule list or nil.
            match unsafe { rules.as_ref() } {
                Some(rules) => this.load(Some(rules)),
                None => {
                    // SAFETY: WebKit passes either an error or nil.
                    let reason = unsafe { error.as_ref() }
                        .map(|error| error.localizedDescription().to_string());
                    log::error!("the rules for a page did not compile: {reason:?}");
                    this.ivars()
                        .window
                        .setTitle(&NSString::from_str("The page cannot be shown safely"));
                }
            }
        });
        // SAFETY: called on the main thread with strings and a block of the right type.
        unsafe {
            match WKContentRuleListStore::defaultStore(self.mtm()) {
                Some(store) => store
                    .compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                        Some(&NSString::from_str("flint-page")),
                        Some(&NSString::from_str(CONTENT_RULES)),
                        Some(&done),
                    ),
                None => log::error!("there is no store for the rules of a page"),
            }
        }
    }

    fn retain_self(&self) -> Retained<Self> {
        // SAFETY: `self` is a live object of this class.
        unsafe { Retained::retain(std::ptr::from_ref(self).cast_mut()) }
            .expect("a reference is never null")
    }

    fn load(&self, rules: Option<&WKContentRuleList>) {
        let state = self.ivars();
        if state.is_closed.get() {
            return;
        }
        let Some(content) = state.window.contentView() else {
            return;
        };
        let Some(view) = web_view::make(
            content.bounds(),
            &state.settings.protections,
            rules,
            state.clicked_at.clone(),
            self.mtm(),
        ) else {
            log::error!("connections of a page cannot be switched off");
            state
                .window
                .setTitle(&NSString::from_str("The page cannot be shown safely"));
            return;
        };
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view.setHidden(true);
        content.addSubview(&view);
        // SAFETY: the delegate outlives the view, which `close` lets go of first.
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(self)));
            view.loadHTMLString_baseURL(&NSString::from_str(&state.settings.document), None);
            let _: () = msg_send![
                self,
                performSelector: sel!(reveal),
                withObject: None::<&AnyObject>,
                afterDelay: REVEAL_AFTER_SECONDS,
            ];
        }
        state.view.replace(Some(view));
    }

    fn reveal(&self) {
        if let Some(view) = self.ivars().view.borrow().as_ref() {
            view.setHidden(false);
            self.ivars().window.makeFirstResponder(Some(view));
        }
    }

    fn allows(&self, action: &WKNavigationAction) -> bool {
        let state = self.ivars();
        // SAFETY: reading what WebKit passed, on the main thread.
        let (target, url, kind) = unsafe {
            (
                action.targetFrame(),
                action
                    .request()
                    .URL()
                    .and_then(|url| url.absoluteString())
                    .map(|url| url.to_string())
                    .unwrap_or_default(),
                action.navigationType(),
            )
        };
        let frame = match &target {
            // SAFETY: as above.
            Some(target) if unsafe { target.isMainFrame() } => Frame::Main,
            Some(_) => Frame::Child,
            None => Frame::New,
        };
        if frame == Frame::Child && state.page_frame.borrow().is_none() {
            state.page_frame.replace(target);
        }
        if !state.settings.protections.navigation_guard {
            return true;
        }
        let is_clicked = kind == WKNavigationType::LinkActivated
            && state
                .clicked_at
                .get()
                .is_some_and(|at| at.elapsed() < CLICK_PATIENCE);
        match state
            .navigation
            .borrow_mut()
            .decide(frame, &url, is_clicked)
        {
            Verdict::Allow => true,
            Verdict::Deny => false,
            Verdict::Ask => {
                // One question for one click.
                state.clicked_at.set(None);
                // Later, as a menu holds up whoever opens it until it is closed.
                // SAFETY: the selector takes the one string passed here.
                unsafe {
                    let _: () = msg_send![
                        self,
                        performSelector: sel!(askAboutLink:),
                        withObject: &*NSString::from_str(&url),
                        afterDelay: 0f64,
                    ];
                }
                false
            }
        }
    }

    fn show_link_menu(&self, url: &NSString) {
        if let Some(on_ask) = &self.ivars().on_ask {
            on_ask(url.to_string());
            return;
        }
        let menu = NSMenu::new(self.mtm());
        // The text of a link in the page can say anything, so the menu says where it goes. An
        // item without an action is disabled.
        // SAFETY: an item with no action and no target.
        let address = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm()),
                &NSString::from_str(&shown_address(&url.to_string())),
                None,
                &NSString::new(),
            )
        };
        menu.addItem(&address);
        for (title, action) in [
            ("Open in Browser", sel!(openLink:)),
            ("Copy Link", sel!(copyLink:)),
        ] {
            // SAFETY: the actions are methods of the target set below, which takes a menu item.
            unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm()),
                    &NSString::from_str(title),
                    Some(action),
                    &NSString::new(),
                );
                item.setTarget(Some(self));
                item.setRepresentedObject(Some(url));
                menu.addItem(&item);
            }
        }
        menu.popUpMenuPositioningItem_atLocation_inView(None, NSEvent::mouseLocation(), None);
    }

    /// Ends the page with its window. Its process is the web engine's, so a page that hangs
    /// does not hold this up.
    fn close(&self) {
        let state = self.ivars();
        if state.is_closed.replace(true) {
            return;
        }
        if let Some(view) = state.view.take() {
            // SAFETY: the view is alive until the end of this block.
            unsafe {
                view.stopLoading();
                view.setNavigationDelegate(None);
                view.setUIDelegate(None);
            }
            view.removeFromSuperview();
        }
        state.page_frame.take();
        // Later, as the registry may hold the last reference to this object.
        // SAFETY: the selector takes nothing.
        unsafe {
            let _: () = msg_send![
                self,
                performSelector: sel!(forget),
                withObject: None::<&AnyObject>,
                afterDelay: 0f64,
            ];
        }
    }
}
