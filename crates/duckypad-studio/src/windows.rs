//! The Save window (Save.dc.html, a sheet on the main window) and the
//! Backups window (Backups.dc.html). Both draw from the main window's
//! `Studio`, so there is one copy of the state.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::design::*;
use crate::panels::{backups, sheet};
use crate::studio::Studio;

pub struct SaveWindow {
    studio: Entity<Studio>,
    _observe: Subscription,
}

impl SaveWindow {
    pub fn new(studio: Entity<Studio>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&studio, |_, _, cx| cx.notify());
        Self {
            studio,
            _observe: observe,
        }
    }
}

impl Render for SaveWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.studio.update(cx, sheet::content);
        v_flex()
            .id("save-window")
            .size_full()
            .overflow_y_scroll()
            .bg(c(0xFFFFFF))
            .text_color(c(INK))
            .font_family(SANS)
            .p(px(28.))
            .children(content)
    }
}

pub struct BackupsWindow {
    studio: Entity<Studio>,
    _observe: Subscription,
}

impl BackupsWindow {
    pub fn new(studio: Entity<Studio>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&studio, |_, _, cx| cx.notify());
        Self {
            studio,
            _observe: observe,
        }
    }
}

impl Render for BackupsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.studio.update(cx, |s, cx| {
            s.ensure_backup_detail();
            backups::render(s, cx).into_any_element()
        });
        div()
            .size_full()
            .bg(c(WINDOW_BG))
            .text_color(c(INK))
            .font_family(SANS)
            .child(content)
    }
}
