//! Temporary: links what the app links of the page window.
#[cfg(target_os = "macos")]
fn main() {
    let settings = html_view::mac::PageSettings {
        title: String::new(),
        document: std::env::args().collect(),
        dark: false,
        background: [0.; 3],
        size: (1., 1.),
        protections: html_view::sandbox::Protections::ALL,
    };
    if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
        html_view::mac::open(settings, None, mtm);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
