#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]
use std::process::Command;

#[expect(clippy::unwrap_used, reason = "Has to return an error")]
fn main() {
    println!("cargo:rerun-if-env-changed=ZED_BUNDLE");
    match std::env::var("ZED_BUNDLE") {
        // `script/bundle-mac` sets this; anything else is a typo that would
        // silently unbundle a published build, so name it instead.
        Ok(bundled) if bundled == "true" || bundled == "false" => {
            println!("cargo:rustc-env=ZED_BUNDLE={bundled}");
        }
        Ok(other) => {
            println!("cargo::error=ZED_BUNDLE must be \"true\" or \"false\", not {other:?}");
        }
        Err(std::env::VarError::NotPresent) => {}
        Err(error) => println!("cargo::error=ZED_BUNDLE is not valid text: {error}"),
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-env=MACOSX_DEPLOYMENT_TARGET=10.15.7");

        // Weakly link ReplayKit to ensure Zed can be used on macOS 10.15+.
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ReplayKit");

        // Seems to be required to enable Swift concurrency
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");

        // Register exported Objective-C selectors, protocols, etc
        println!("cargo:rustc-link-arg=-Wl,-ObjC");

        // weak link to support Catalina
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");

        link_clang_runtime();
    }

    // Populate git sha environment variable if git is available
    println!("cargo:rerun-if-changed=../../.git/logs/HEAD");
    println!(
        "cargo:rustc-env=TARGET={}",
        std::env::var("TARGET").unwrap()
    );

    let git_sha = match std::env::var("ZED_COMMIT_SHA").ok() {
        Some(git_sha) => {
            // In deterministic build environments such as Nix, we inject the commit sha into the build script.
            Some(git_sha)
        }
        None => {
            if let Some(output) = Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                && output.status.success()
            {
                let git_sha = String::from_utf8_lossy(&output.stdout);
                Some(git_sha.trim().to_string())
            } else {
                None
            }
        }
    };

    if let Some(git_sha) = git_sha {
        println!("cargo:rustc-env=ZED_COMMIT_SHA={git_sha}");

        if let Some(build_identifier) = option_env!("GITHUB_RUN_NUMBER") {
            println!("cargo:rustc-env=ZED_BUILD_ID={build_identifier}");
        }

        if let Ok(build_profile) = std::env::var("PROFILE")
            && build_profile == "release"
        {
            // This is currently the best way to make `cargo build ...`'s build script
            // to print something to stdout without extra verbosity.
            println!("cargo::warning=Info: using '{git_sha}' hash for ZED_COMMIT_SHA env var");
        }
    }
}

/// The Metal code of the speech library asks `@available`, which calls
/// `__isPlatformVersionAtLeast` in clang's runtime. Rust links without that runtime and has its own
/// copy of the function in `std`, which the release build's LTO drops because no Rust code calls it.
fn link_clang_runtime() {
    // Elsewhere the code is only checked, never linked, and there is no Xcode to ask.
    if !std::env::var("HOST").is_ok_and(|host| host.contains("apple")) {
        return;
    }
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    let output = Command::new("xcrun")
        .args(["clang", "--print-resource-dir"])
        .output()
        .expect("`xcrun clang --print-resource-dir` has to run; install Xcode");
    assert!(
        output.status.success(),
        "`xcrun clang --print-resource-dir` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let resources = String::from_utf8_lossy(&output.stdout);
    let library = std::path::Path::new(resources.trim()).join("lib/darwin/libclang_rt.osx.a");
    assert!(
        library.is_file(),
        "clang's runtime library is missing at {}; repair the Xcode installation",
        library.display()
    );
    println!("cargo:rustc-link-arg={}", library.display());
}
