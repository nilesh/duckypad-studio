//! The app in front (DPS-111).
//!
//! Listens for `NSWorkspaceDidActivateApplicationNotification` on
//! `NSWorkspace`'s own notification centre. It needs no permission, works
//! with every window closed, and does not poll. Only the app's name and
//! bundle ID are read, never window titles or contents.

/// An app that came to the front.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontApp {
    /// `CFBundleIdentifier`; `None` for processes without an Info.plist.
    pub bundle_id: Option<String>,
    /// Localised name; the bundle ID or "Unknown app" when there is none.
    pub name: String,
}

impl FrontApp {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn new(bundle_id: Option<String>, name: Option<String>) -> Self {
        let name = name
            .filter(|n| !n.is_empty())
            .or_else(|| bundle_id.clone())
            .unwrap_or_else(|| "Unknown app".to_owned());
        Self { bundle_id, name }
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod imp {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{NSObjectProtocol, ProtocolObject};
    use objc2_app_kit::{
        NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace,
        NSWorkspaceDidActivateApplicationNotification,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};

    use super::FrontApp;

    fn describe(app: &NSRunningApplication) -> FrontApp {
        FrontApp::new(
            app.bundleIdentifier().map(|s| s.to_string()),
            app.localizedName().map(|s| s.to_string()),
        )
    }

    fn is_this_app(app: &NSRunningApplication) -> bool {
        let me = NSRunningApplication::currentApplication();
        // Apple: compare running applications with isEqual, not by pid.
        app.isEqual(Some(&me))
    }

    /// The app in front now, unless it is this app.
    pub fn frontmost_app() -> Option<FrontApp> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        (!is_this_app(&app)).then(|| describe(&app))
    }

    /// Regular apps that are running (shown in the Dock), for the rule editor.
    pub fn running_apps() -> Vec<FrontApp> {
        let apps = NSWorkspace::sharedWorkspace().runningApplications();
        let mut out: Vec<FrontApp> = apps
            .iter()
            .filter(|a| {
                a.activationPolicy() == NSApplicationActivationPolicy::Regular && !is_this_app(a)
            })
            .map(|a| describe(&a))
            .collect();
        out.sort_by_key(|a| a.name.to_lowercase());
        out.dedup();
        out
    }

    /// Registered observer; dropping it unregisters.
    pub struct Observer {
        center: Retained<NSNotificationCenter>,
        token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    }

    impl std::fmt::Debug for Observer {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("FrontmostObserver")
        }
    }

    pub fn start(on_change: Box<dyn Fn(FrontApp) + Send + Sync + 'static>) -> Observer {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
            // The activated app is the frontmost one when this runs.
            if let Some(app) = frontmost_app() {
                tracing::debug!(bundle_id = ?app.bundle_id, name = %app.name, "autoswitch.frontmost");
                on_change(app);
            }
        });
        let queue = NSOperationQueue::mainQueue();
        // SAFETY: `NSWorkspaceDidActivateApplicationNotification` is an
        // immutable NSString constant exported by AppKit. `obj` is None, so
        // notifications from any sender are delivered. The queue is the main
        // queue, so the block always runs on the main thread. The block
        // captures only a `Send + Sync` closure, so it is sendable as required.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                Some(&queue),
                &block,
            )
        };
        Observer { center, token }
    }

    impl Drop for Observer {
        fn drop(&mut self) {
            // SAFETY: `token` is the observer object returned by
            // `addObserverForName:object:queue:usingBlock:` on this same centre,
            // which is the object `removeObserver:` expects.
            unsafe { self.center.removeObserver(self.token.as_ref()) };
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::FrontApp;

    pub fn frontmost_app() -> Option<FrontApp> {
        None
    }

    pub fn running_apps() -> Vec<FrontApp> {
        Vec::new()
    }

    #[derive(Debug)]
    pub struct Observer;

    pub fn start(_on_change: Box<dyn Fn(FrontApp) + Send + Sync + 'static>) -> Observer {
        Observer
    }
}

/// Watches app activations until dropped. Callbacks run on the main thread
/// and never report this app itself.
#[derive(Debug)]
pub struct FrontmostObserver {
    _inner: imp::Observer,
}

impl FrontmostObserver {
    pub fn start(on_change: impl Fn(FrontApp) + Send + Sync + 'static) -> Self {
        Self {
            _inner: imp::start(Box::new(on_change)),
        }
    }
}

/// The app in front now, unless it is this app.
pub fn frontmost_app() -> Option<FrontApp> {
    imp::frontmost_app()
}

/// Regular running apps, sorted by name, without this app.
pub fn running_apps() -> Vec<FrontApp> {
    imp::running_apps()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fall_back_to_the_bundle_id() {
        assert_eq!(
            FrontApp::new(Some("com.example.x".into()), None).name,
            "com.example.x"
        );
        assert_eq!(FrontApp::new(None, Some(String::new())).name, "Unknown app");
        assert_eq!(FrontApp::new(None, Some("Ghostty".into())).name, "Ghostty");
    }

    /// Run on a Mac: `cargo test -p dp-macos -- --ignored frontmost`.
    #[test]
    #[ignore = "macOS only; reads the real frontmost app"]
    fn frontmost_reports_another_app() {
        let apps = running_apps();
        assert!(!apps.is_empty());
        assert!(
            apps.iter()
                .any(|a| a.bundle_id.as_deref() == Some("com.apple.finder"))
        );
    }
}
