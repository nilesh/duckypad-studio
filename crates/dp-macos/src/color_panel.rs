//! The macOS system colour panel (DPS-101): open it with a colour and read
//! the colour the user picks, as 8-bit sRGB.
//!
//! The app polls [`picked`] while the panel is open instead of registering
//! an Objective-C target, which keeps this bridge free of `unsafe`.

/// An 8-bit sRGB colour.
pub type Rgb8 = (u8, u8, u8);

/// Converts a 0.0 to 1.0 component to 0 to 255, rounding.
fn to_u8(v: f64) -> u8 {
    // The clamp keeps the cast in range.
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn to_unit(v: u8) -> f64 {
    f64::from(v) / 255.0
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Rgb8, to_u8, to_unit};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSColor, NSColorPanel, NSColorSpace};

    /// Opens the shared panel showing `initial`. Returns false off the main thread.
    pub fn open(initial: Rgb8) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let panel = NSColorPanel::sharedColorPanel(mtm);
        panel.setShowsAlpha(false);
        panel.setContinuous(true);
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(
            to_unit(initial.0),
            to_unit(initial.1),
            to_unit(initial.2),
            1.0,
        );
        panel.setColor(&color);
        panel.orderFront(None);
        true
    }

    /// The panel's colour while it is open; `None` once it is closed.
    pub fn picked() -> Option<Rgb8> {
        let mtm = MainThreadMarker::new()?;
        if !NSColorPanel::sharedColorPanelExists(mtm) {
            return None;
        }
        let panel = NSColorPanel::sharedColorPanel(mtm);
        if !panel.isVisible() {
            return None;
        }
        let srgb = panel
            .color()
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
        Some((
            to_u8(srgb.redComponent()),
            to_u8(srgb.greenComponent()),
            to_u8(srgb.blueComponent()),
        ))
    }

    /// Closes the panel if it is open.
    pub fn close() {
        if let Some(mtm) = MainThreadMarker::new()
            && NSColorPanel::sharedColorPanelExists(mtm)
        {
            NSColorPanel::sharedColorPanel(mtm).orderOut(None);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::Rgb8;

    pub fn open(_: Rgb8) -> bool {
        let _ = (super::to_u8, super::to_unit);
        false
    }

    pub fn picked() -> Option<Rgb8> {
        None
    }

    pub fn close() {}
}

pub use imp::{close, open, picked};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_red_gives_255_0_0() {
        assert_eq!((to_u8(1.0), to_u8(0.0), to_u8(0.0)), (255, 0, 0));
        assert_eq!(to_u8(to_unit(84)), 84);
        assert_eq!(to_u8(1.2), 255);
        assert_eq!(to_u8(-0.1), 0);
    }
}
