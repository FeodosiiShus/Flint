//! Temporary: the same without the page window.
#[cfg(target_os = "macos")]
fn main() {
    if let Some(mtm) = objc2_foundation::MainThreadMarker::new() {
        objc2_app_kit::NSApplication::sharedApplication(mtm);
    }
    println!("{}", std::env::args().collect::<String>());
}

#[cfg(not(target_os = "macos"))]
fn main() {}
