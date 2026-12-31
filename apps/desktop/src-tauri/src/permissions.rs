//! What macOS has to allow before DeskSpan can show or control the screen.
//! Elsewhere nothing needs allowing.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Permissions {
    /// Recording the screen (the picture and the sound).
    pub screen: bool,
    /// Touch, pen, mouse and keys from a device.
    pub control: bool,
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestPostEventAccess() -> bool;
}

/// Only looks; never brings up a question.
#[cfg(target_os = "macos")]
pub fn look() -> Permissions {
    // SAFETY: no arguments, callable from any thread.
    unsafe {
        Permissions {
            screen: CGPreflightScreenCaptureAccess(),
            control: CGPreflightPostEventAccess(),
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn look() -> Permissions {
    Permissions {
        screen: true,
        control: true,
    }
}

/// Puts DeskSpan in the list on that page of System Settings, so there is a
/// switch to turn on. macOS shows its own question the first time only.
#[cfg(target_os = "macos")]
pub fn list_in_settings(control: bool) {
    // SAFETY: as above.
    unsafe {
        if control {
            CGRequestPostEventAccess();
        } else {
            CGRequestScreenCaptureAccess();
        }
    }
}
