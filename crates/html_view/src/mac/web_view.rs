//! A web view with nothing of the app and nothing of the system within its reach.

use std::{cell::Cell, rc::Rc, time::Instant};

use objc2::{MainThreadOnly as _, msg_send, rc::Retained, sel};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol as _, NSRect, NSString};
use objc2_web_kit::{
    WKAudiovisualMediaTypes, WKContentRuleList, WKPreferences, WKUserScript,
    WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};

use super::PageView;
use crate::sandbox::{ISOLATION_SCRIPT, Protections};

pub(super) fn make(
    frame: NSRect,
    protections: &Protections,
    rules: Option<&WKContentRuleList>,
    clicked_at: Rc<Cell<Option<Instant>>>,
    mtm: MainThreadMarker,
) -> Retained<WKWebView> {
    // SAFETY: plain settings of a new configuration, on the main thread.
    unsafe {
        let configuration = WKWebViewConfiguration::new(mtm);
        if protections.private_data_store {
            configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        }
        configuration.setAllowsAirPlayForMediaPlayback(false);
        configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::All);
        restrict(&configuration.preferences(), protections);
        let content = configuration.userContentController();
        if let Some(rules) = rules {
            content.addContentRuleList(rules);
        }
        if protections.isolation_script {
            content.addUserScript(
                &WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                    WKUserScript::alloc(mtm),
                    &NSString::from_str(ISOLATION_SCRIPT),
                    WKUserScriptInjectionTime::AtDocumentStart,
                    false,
                ),
            );
        }
        let view = PageView::alloc(mtm).set_ivars(clicked_at);
        let view: Retained<PageView> =
            msg_send![super(view), initWithFrame: frame, configuration: &*configuration];
        view.setAllowsLinkPreview(false);
        view.setAllowsBackForwardNavigationGestures(false);
        // A file that is dropped on a page would be handed to it.
        view.unregisterDraggedTypes();
        Retained::into_super(view)
    }
}

/// # Safety
///
/// `preferences` must be used on the main thread.
unsafe fn restrict(preferences: &WKPreferences, protections: &Protections) {
    // SAFETY: the caller's, and the private setter is called only where it exists.
    unsafe {
        preferences.setJavaScriptCanOpenWindowsAutomatically(false);
        preferences.setFraudulentWebsiteWarningEnabled(false);
        if protections.isolation_script
            && preferences.respondsToSelector(sel!(_setPeerConnectionEnabled:))
        {
            let _: () = msg_send![preferences, _setPeerConnectionEnabled: false];
        }
    }
}
