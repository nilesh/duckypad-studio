//! Small NSApplication helpers (DPS-120).

/// Unhides the app after `hide` (bringing back its windows).
pub fn unhide() {
    imp::unhide()
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    pub fn unhide() {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).unhide(None);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn unhide() {}
}
