//! What cuts a page off: the document around it, the rules for its loads and what it may
//! navigate to. None of it needs the system, so it is tested everywhere.

/// The layers that keep a page to itself. Every one is on in the app; a test takes one out to
/// show that it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protections {
    /// The page runs in a frame with an origin of its own that may do nothing but run scripts.
    pub sandboxed_frame: bool,
    /// The document around the frame has a policy the frame takes over and cannot take back.
    pub content_security_policy: bool,
    /// The web engine refuses every load that is not part of the page itself.
    pub content_rules: bool,
    /// Every navigation after the first is refused.
    pub navigation_guard: bool,
    /// Cookies and storage live only as long as the window.
    pub private_data_store: bool,
    /// The connections that no policy covers are taken away before the page runs.
    pub isolation_script: bool,
}

impl Protections {
    pub const ALL: Self = Self {
        sandboxed_frame: true,
        content_security_policy: true,
        content_rules: true,
        navigation_guard: true,
        private_data_store: true,
        isolation_script: true,
    };

    pub const NONE: Self = Self {
        sandboxed_frame: false,
        content_security_policy: false,
        content_rules: false,
        navigation_guard: false,
        private_data_store: false,
        isolation_script: false,
    };
}

pub const POLICY: &str = "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval'; \
    style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; \
    connect-src 'none'; frame-src 'none'; child-src 'none'; worker-src 'none'; \
    object-src 'none'; form-action 'none'; base-uri 'none'";

/// The rules of the web engine's content blocker: everything is refused but what a page carries
/// in itself.
pub const CONTENT_RULES: &str = r#"[
    {"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
    {"trigger": {"url-filter": "^about:"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^data:"}, "action": {"type": "ignore-previous-rules"}},
    {"trigger": {"url-filter": "^blob:"}, "action": {"type": "ignore-previous-rules"}}
]"#;

/// Runs in every frame before the page does. It takes away what no other layer covers, and
/// scrolls to the target of a link within the page, which in a frame would load another document.
pub const ISOLATION_SCRIPT: &str = r##"(() => {
    for (const name of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel",
        "RTCSessionDescription", "RTCIceCandidate"]) {
        Object.defineProperty(window, name, { value: undefined, configurable: false });
    }
    Object.defineProperty(Navigator.prototype, "geolocation",
        { value: undefined, configurable: false });
    addEventListener("click", (event) => {
        const link = event.target.closest?.('a[href^="#"]');
        if (!link) return;
        event.preventDefault();
        const name = link.getAttribute("href").slice(1);
        const target = document.getElementById(name) ?? document.getElementsByName(name)[0];
        (target ?? document.documentElement).scrollIntoView();
    }, true);
})();"##;

/// The page's own title, if it names one.
pub fn title(source: &str) -> Option<&str> {
    let lowercase = source.to_ascii_lowercase();
    let tag = lowercase.find("<title")?;
    let start = tag + lowercase[tag..].find('>')? + 1;
    let end = start + lowercase[start..].find("</title")?;
    let title = source[start..end].trim();
    (!title.is_empty()).then_some(title)
}

/// The document the window loads: the page stands in a frame inside it, as text in an attribute,
/// so that nothing the page says can change what stands around it.
pub fn document(source: &str, dark: bool, background: &str, protections: Protections) -> String {
    let scheme = if dark { "dark" } else { "light" };
    let page = if is_picture(source) {
        format!("<!doctype html><body style=\"margin:0\">{source}")
    } else {
        source.to_string()
    };
    let escaped = page.replace('&', "&amp;").replace('"', "&quot;");
    let policy = if protections.content_security_policy {
        format!("<meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">")
    } else {
        String::new()
    };
    let sandbox = if protections.sandboxed_frame {
        " sandbox=\"allow-scripts allow-popups\""
    } else {
        ""
    };
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">{policy}\
         <meta http-equiv=\"x-dns-prefetch-control\" content=\"off\">\
         <style>:root{{color-scheme:{scheme}}}\
         html,body{{margin:0;height:100%;overflow:hidden;background:{background}}}\
         iframe{{border:0;display:block;width:100%;height:100%}}</style></head>\
         <body><iframe{sandbox} referrerpolicy=\"no-referrer\" srcdoc=\"{escaped}\"></iframe>\
         </body></html>"
    )
}

fn is_picture(source: &str) -> bool {
    let start = source.trim_start();
    start.starts_with("<svg") || (start.starts_with("<?xml") && start.contains("<svg"))
}

/// Where a navigation would show what it loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Main,
    Child,
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Refused, and the user is asked about the web link they clicked.
    Ask,
    Deny,
}

/// Lets the window load its document and the page in it once, and nothing after that.
#[derive(Debug, Default)]
pub struct Navigation {
    has_loaded_document: bool,
    has_loaded_page: bool,
}

impl Navigation {
    /// `is_clicked` says that a link was followed right after the user pressed it, so that a
    /// script cannot ask on its own.
    pub fn decide(&mut self, frame: Frame, url: &str, is_clicked: bool) -> Verdict {
        let first = match (frame, url) {
            (Frame::Main, "about:blank") => Some(&mut self.has_loaded_document),
            (Frame::Child, "about:srcdoc") => Some(&mut self.has_loaded_page),
            _ => None,
        };
        if let Some(loaded) = first
            && !*loaded
        {
            *loaded = true;
            return Verdict::Allow;
        }
        if is_clicked && is_web_link(url) {
            Verdict::Ask
        } else {
            Verdict::Deny
        }
    }
}

fn is_web_link(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto", "tel"]
            .iter()
            .any(|web| scheme.eq_ignore_ascii_case(web))
    })
}
