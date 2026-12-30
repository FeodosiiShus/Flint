//! A web view with nothing of the app and nothing of the system within its reach.

use std::{cell::Cell, rc::Rc, time::Instant};

use objc2::{ClassType as _, MainThreadOnly as _, msg_send, rc::Retained, runtime::AnyObject, sel};
use objc2_foundation::{MainThreadMarker, NSArray, NSObjectProtocol as _, NSRect, NSString};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentRuleList, WKPreferences, WKUserScript,
    WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};

use super::PageView;
use crate::sandbox::{ISOLATION_SCRIPT, LINK_SCRIPT, Protections};

/// The engine's own name for opening connections before anything is loaded over them.
const PRECONNECT_FEATURE: &str = "LinkPreconnect";

/// Whether this system lets connections ahead of a load be switched off, which macOS does from
/// 13.3 on. No policy and no rule stops them, so without it no page is shown.
pub(crate) fn can_isolate() -> bool {
    // SAFETY: asks the class whether it has the method.
    unsafe { msg_send![WKPreferences::class(), respondsToSelector: sel!(_features)] }
}

pub(super) fn make(
    frame: NSRect,
    protections: &Protections,
    rules: Option<&WKContentRuleList>,
    clicked_at: Rc<Cell<Option<Instant>>>,
    mtm: MainThreadMarker,
) -> Option<Retained<WKWebView>> {
    // SAFETY: plain settings of a new configuration, on the main thread.
    unsafe {
        let configuration = WKWebViewConfiguration::new(mtm);
        if protections.private_data_store {
            configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        }
        configuration.setAllowsAirPlayForMediaPlayback(false);
        configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::All);
        let preferences = configuration.preferences();
        restrict(&preferences);
        if protections.isolation && !isolate(&preferences) {
            return None;
        }
        let content = configuration.userContentController();
        if let Some(rules) = rules {
            content.addContentRuleList(rules);
        }
        let isolation = protections.isolation.then_some(ISOLATION_SCRIPT);
        for script in isolation.into_iter().chain([LINK_SCRIPT]) {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm),
                &NSString::from_str(script),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
            );
            content.addUserScript(&script);
        }
        let view = PageView::alloc(mtm).set_ivars(clicked_at);
        let view: Retained<PageView> =
            msg_send![super(view), initWithFrame: frame, configuration: &*configuration];
        view.setAllowsLinkPreview(false);
        view.setAllowsBackForwardNavigationGestures(false);
        // A file that is dropped on a page would be handed to it.
        view.unregisterDraggedTypes();
        Some(Retained::into_super(view))
    }
}

/// # Safety
///
/// `preferences` must be used on the main thread.
unsafe fn restrict(preferences: &WKPreferences) {
    // SAFETY: the caller's.
    unsafe {
        preferences.setJavaScriptCanOpenWindowsAutomatically(false);
        preferences.setFraudulentWebsiteWarningEnabled(false);
    }
}

/// Switches off peer connections, names looked up ahead and connections opened ahead. Returns
/// whether the last one, which nothing else stops, is off.
///
/// # Safety
///
/// `preferences` must be used on the main thread.
unsafe fn isolate(preferences: &WKPreferences) -> bool {
    if !can_isolate() {
        return false;
    }
    // SAFETY: the caller's, and each private method is called only where it exists.
    unsafe {
        if preferences.respondsToSelector(sel!(_setPeerConnectionEnabled:)) {
            let _: () = msg_send![preferences, _setPeerConnectionEnabled: false];
        }
        if preferences.respondsToSelector(sel!(_setDNSPrefetchingEnabled:)) {
            let _: () = msg_send![preferences, _setDNSPrefetchingEnabled: false];
        }
        let features: Retained<NSArray<AnyObject>> = msg_send![WKPreferences::class(), _features];
        let mut is_off = false;
        for feature in features.iter() {
            let key: Retained<NSString> = msg_send![&*feature, key];
            if key.to_string().starts_with(PRECONNECT_FEATURE) {
                let _: () = msg_send![preferences, _setEnabled: false, forFeature: &*feature];
                is_off = true;
            }
        }
        is_off
    }
}
