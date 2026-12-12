//! The menu bar item (DPS-120): an `NSStatusItem` with a template icon, a
//! title (the duckyPad's profile, or "Paused") and a menu.
//!
//! GPUI has no status-item API (design document: Running with no window),
//! so the item and its menu are built here with objc2-app-kit. Menu clicks
//! reach the app through a small Objective-C target class that calls a Rust
//! closure with the item's id, on the main thread.

/// One line of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// Grey text that cannot be clicked (the status line).
    Info(String),
    /// A clickable item. `checked` shows a check mark; `key` is a key
    /// equivalent shown with Cmd (for example "q").
    Item {
        id: u32,
        title: String,
        checked: bool,
        enabled: bool,
        key: Option<String>,
    },
    Separator,
}

impl MenuEntry {
    pub fn item(id: u32, title: impl Into<String>) -> Self {
        MenuEntry::Item {
            id,
            title: title.into(),
            checked: false,
            enabled: true,
            key: None,
        }
    }

    pub fn check(id: u32, title: impl Into<String>, checked: bool) -> Self {
        MenuEntry::Item {
            id,
            title: title.into(),
            checked,
            enabled: true,
            key: None,
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol};
    use objc2::{
        AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
    };
    use objc2_app_kit::{
        NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuItem, NSStatusBar,
        NSStatusItem, NSVariableStatusItemLength,
    };
    use objc2_foundation::{NSData, NSSize, NSString};

    use super::MenuEntry;

    pub struct TargetIvars {
        on_select: Box<dyn Fn(u32)>,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and this class
        // does not implement Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "DPSStatusMenuTarget"]
        #[ivars = TargetIvars]
        pub struct MenuTarget;

        impl MenuTarget {
            // SAFETY: the signature matches an NSMenuItem action
            // (`- (void)menuItemClicked:(NSMenuItem *)sender`).
            #[unsafe(method(menuItemClicked:))]
            fn menu_item_clicked(&self, sender: &NSMenuItem) {
                if let Ok(id) = u32::try_from(sender.tag()) {
                    (self.ivars().on_select)(id);
                }
            }
        }

        unsafe impl NSObjectProtocol for MenuTarget {}
    );

    impl MenuTarget {
        fn new(mtm: MainThreadMarker, on_select: Box<dyn Fn(u32)>) -> Retained<Self> {
            let this = Self::alloc(mtm).set_ivars(TargetIvars { on_select });
            // SAFETY: NSObject's `init` on a freshly allocated object.
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct Item {
        item: Retained<NSStatusItem>,
        menu: Retained<NSMenu>,
        target: Retained<MenuTarget>,
        mtm: MainThreadMarker,
    }

    impl std::fmt::Debug for Item {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("StatusItem")
        }
    }

    pub fn new(icon_png: &[u8], on_select: Box<dyn Fn(u32)>) -> Option<Item> {
        let mtm = MainThreadMarker::new()?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = item.button(mtm) {
            let data = NSData::with_bytes(icon_png);
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                // A template image follows light and dark menu bars.
                image.setTemplate(true);
                image.setSize(NSSize::new(16.0, 16.0));
                button.setImage(Some(&image));
            }
        }
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        item.setMenu(Some(&menu));
        let target = MenuTarget::new(mtm, on_select);
        Some(Item {
            item,
            menu,
            target,
            mtm,
        })
    }

    impl Item {
        pub fn set_title(&self, title: &str) {
            if let Some(button) = self.item.button(self.mtm) {
                // A leading space keeps the text off the icon.
                let t = if title.is_empty() {
                    String::new()
                } else {
                    format!(" {title}")
                };
                button.setTitle(&NSString::from_str(&t));
            }
        }

        pub fn set_menu(&self, entries: &[MenuEntry]) {
            self.menu.removeAllItems();
            for entry in entries {
                let item = match entry {
                    MenuEntry::Separator => NSMenuItem::separatorItem(self.mtm),
                    MenuEntry::Info(text) => {
                        // SAFETY: a nil action is allowed; the item is disabled.
                        let item = unsafe {
                            NSMenuItem::initWithTitle_action_keyEquivalent(
                                NSMenuItem::alloc(self.mtm),
                                &NSString::from_str(text),
                                None,
                                &NSString::from_str(""),
                            )
                        };
                        item.setEnabled(false);
                        item
                    }
                    MenuEntry::Item {
                        id,
                        title,
                        checked,
                        enabled,
                        key,
                    } => {
                        let key = key.clone().unwrap_or_default();
                        // SAFETY: `menuItemClicked:` is implemented by
                        // `MenuTarget` with the action signature.
                        let item = unsafe {
                            NSMenuItem::initWithTitle_action_keyEquivalent(
                                NSMenuItem::alloc(self.mtm),
                                &NSString::from_str(title),
                                Some(sel!(menuItemClicked:)),
                                &NSString::from_str(&key),
                            )
                        };
                        // SAFETY: the target is a `MenuTarget`, which responds
                        // to the item's action and lives as long as this Item.
                        unsafe { item.setTarget(Some(&self.target)) };
                        item.setTag(isize::try_from(*id).unwrap_or(-1));
                        item.setEnabled(*enabled);
                        item.setState(if *checked {
                            NSControlStateValueOn
                        } else {
                            NSControlStateValueOff
                        });
                        item
                    }
                };
                self.menu.addItem(&item);
            }
        }
    }

    impl Drop for Item {
        fn drop(&mut self) {
            NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::MenuEntry;

    #[derive(Debug)]
    pub struct Item;

    pub fn new(_icon_png: &[u8], _on_select: Box<dyn Fn(u32)>) -> Option<Item> {
        None
    }

    impl Item {
        pub fn set_title(&self, _title: &str) {}
        pub fn set_menu(&self, _entries: &[MenuEntry]) {}
    }
}

/// The app's menu bar item. Removed from the menu bar when dropped.
#[derive(Debug)]
pub struct StatusItem {
    inner: imp::Item,
    shown: std::cell::RefCell<(String, Vec<MenuEntry>)>,
}

impl StatusItem {
    /// Creates the item on the main thread; `None` elsewhere or off macOS.
    /// `on_select` is called on the main thread with the clicked item's id.
    pub fn new(icon_png: &[u8], on_select: impl Fn(u32) + 'static) -> Option<Self> {
        imp::new(icon_png, Box::new(on_select)).map(|inner| Self {
            inner,
            shown: std::cell::RefCell::new((String::from("\u{0}"), Vec::new())),
        })
    }

    /// Updates the title and menu, only when they changed.
    pub fn update(&self, title: &str, entries: Vec<MenuEntry>) {
        let mut shown = self.shown.borrow_mut();
        if shown.0 != title {
            self.inner.set_title(title);
            shown.0 = title.to_owned();
        }
        if shown.1 != entries {
            self.inner.set_menu(&entries);
            shown.1 = entries;
        }
    }
}
