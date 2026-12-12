//! Design tokens copied from the design canvas ("duckyPad Studio screens":
//! Main, TitleBar, ProfileMenu, ProfileSettings, DevicePanel, Save). Change a
//! value here only together with the mockup.

use std::borrow::Cow;

use dp_model::Rgb;
use gpui_kit::component::Theme;
use gpui_kit::*;

pub const INK: u32 = 0x1D1D1F;
pub const INK_2: u32 = 0x45454C;
pub const MUTED: u32 = 0x55555C;
pub const MUTED_2: u32 = 0x6B6B72;
pub const BORDER: u32 = 0xCFCFD6;
pub const BORDER_SOFT: u32 = 0xE0E0E5;
pub const POPOVER_BORDER: u32 = 0xD8D8DE;
pub const WINDOW_BG: u32 = 0xF6F6F8;
pub const PANEL_BG: u32 = 0xFAFAFB;
pub const SEGMENT_BG: u32 = 0xECECF0;
pub const BLUE: u32 = 0x0A5FD6;
pub const BLUE_INK: u32 = 0x0A4FB3;
pub const BLUE_TINT: u32 = 0xE9EEF8;
pub const GREEN: u32 = 0x1F8A43;
pub const GREEN_INK: u32 = 0x1F6B35;
pub const GREEN_TINT: u32 = 0xE6F4EA;
pub const RED: u32 = 0xB42318;
pub const RED_TINT: u32 = 0xFDECEA;
pub const AMBER_INK: u32 = 0x8A3A00;
pub const AMBER_TINT: u32 = 0xFFF4E5;
pub const SELECT_RING: u32 = 0x4C8DF6;
pub const OLED_TEXT: u32 = 0x6FD8F2;
pub const SHEET_BACKDROP: u32 = 0xD9D9DE;

/// Script syntax colours (Main.dc.html `tok`).
pub const SYN_COMMENT: u32 = 0x6B6B72;
pub const SYN_KEYWORD: u32 = 0x0A4FB3;
pub const SYN_STRING: u32 = 0x1F6B35;
pub const SYN_NUMBER: u32 = 0xA33A00;

/// Key colour swatches (Main.dc.html `pal`).
pub const KEY_SWATCHES: [(&str, Rgb); 8] = [
    ("Green", Rgb(0x1F, 0x8A, 0x43)),
    ("Orange", Rgb(0xE8, 0x59, 0x0C)),
    ("Amber", Rgb(0xF5, 0x9E, 0x0B)),
    ("Blue", Rgb(0x25, 0x63, 0xEB)),
    ("Purple", Rgb(0x7C, 0x3A, 0xED)),
    ("Teal", Rgb(0x08, 0x91, 0xB2)),
    ("Pink", Rgb(0xDB, 0x27, 0x77)),
    ("White", Rgb(0xF4, 0xF4, 0xF6)),
];

/// Profile colour swatches (ProfileSettings.dc.html `pal`).
pub const PROFILE_SWATCHES: [(&str, Rgb); 8] = [
    ("Purple", Rgb(0x54, 0x16, 0xB4)),
    ("Green", Rgb(0x1F, 0x8A, 0x43)),
    ("Orange", Rgb(0xE8, 0x59, 0x0C)),
    ("Amber", Rgb(0xF5, 0x9E, 0x0B)),
    ("Blue", Rgb(0x25, 0x63, 0xEB)),
    ("Teal", Rgb(0x08, 0x91, 0xB2)),
    ("Pink", Rgb(0xDB, 0x27, 0x77)),
    ("White", Rgb(0xF4, 0xF4, 0xF6)),
];

pub const SANS: &str = "Inter";
pub const MONO: &str = "JetBrains Mono";

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn ca(hex: u32, alpha: f32) -> Hsla {
    let mut h: Hsla = rgb(hex).into();
    h.a = alpha;
    h
}

pub fn of(k: Rgb) -> Hsla {
    rgb((u32::from(k.0) << 16) | (u32::from(k.1) << 8) | u32::from(k.2)).into()
}

/// `mix(h, a, w)` from the mockup: each channel `v * a + w * (1 - a)`.
pub fn mix(k: Rgb, a: f32, w: f32) -> Hsla {
    let ch = |v: u8| ((f32::from(v) * a + w * (1.0 - a)).round().clamp(0.0, 255.0)) / 255.0;
    Rgba {
        r: ch(k.0),
        g: ch(k.1),
        b: ch(k.2),
        a: 1.0,
    }
    .into()
}

/// `rgba(h, a)` from the mockup.
pub fn with_alpha(k: Rgb, a: f32) -> Hsla {
    let mut h = of(k);
    h.a = a;
    h
}

pub fn shadow(color: Hsla, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// Popover surface shared by the profile menu, profile settings and device
/// panel: white, 1px #D8D8DE, radius 12, shadow 0 8 24 rgba(0,0,0,.12).
pub fn popover() -> Div {
    div()
        .w(px(320.))
        .bg(c(0xFFFFFF))
        .border_1()
        .border_color(c(POPOVER_BORDER))
        .rounded(px(12.))
        .shadow(vec![shadow(ca(0x000000, 0.12), 8., 24., 0.)])
        .text_color(c(INK))
        .font_family(SANS)
}

/// Registers the embedded fonts and points the theme at them.
pub fn install_fonts(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/Inter-Bold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf").as_slice()),
    ];
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        tracing::warn!(error = %e, "embedded fonts not loaded; using system fonts");
    }
    let theme = Theme::global_mut(cx);
    theme.font_family = SANS.into();
    theme.mono_font_family = MONO.into();
    theme.mono_font_size = px(14.);
}

/// The app icon (C2) for the title bar.
pub fn app_icon() -> std::sync::Arc<Image> {
    std::sync::Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../assets/icon/AppIcon.iconset/icon_32x32@2x.png").to_vec(),
    ))
}

/// A Lucide icon from the bundled set by file name (for icons the component
/// library's `IconName` does not list).
pub fn lucide(name: &str) -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::new(gpui_kit::component::IconName::Check)
        .path(SharedString::from(format!("icons/{name}.svg")))
}
