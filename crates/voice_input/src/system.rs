use crate::VoiceError;

/// The speech library uses parts of Accelerate and Metal that older systems lack, so nothing of it
/// may run there.
#[cfg(target_os = "macos")]
pub(crate) fn check() -> Result<(), VoiceError> {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    use objc2_foundation::NSProcessInfo;

    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    if (version.majorVersion, version.minorVersion) < (13, 3) {
        return Err(VoiceError::UnsupportedSystem);
    }
    // SAFETY: the constant is set by AVFoundation before any code of ours runs.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
        return Ok(());
    };
    // SAFETY: asking for the status of audio is allowed at any time and shows nothing.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status == AVAuthorizationStatus::Denied || status == AVAuthorizationStatus::Restricted {
        return Err(VoiceError::PermissionDenied);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn check() -> Result<(), VoiceError> {
    Ok(())
}
