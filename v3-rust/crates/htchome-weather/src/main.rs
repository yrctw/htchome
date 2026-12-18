//! HTC Home Weather widget（Rust + GPUI 重寫）。
//!
//! 本階段僅為可編譯骨架：開窗顯示「尚未實作」佔位畫面，不以假資料冒充。
//! 待移植範圍見專案根目錄 PARITY.md。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use htchome_ui::{Assets, PlaceholderView, embedded_fonts};

fn main() {
    application().with_assets(Assets).run(|cx: &mut App| {
        let _ = cx.text_system().add_fonts(embedded_fonts());
        let bounds = Bounds::centered(None, size(px(300.0), px(480.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| {
                    PlaceholderView::new(
                        "Weather",
                        "Weather widget 尚未實作（Large/Medium/Small/Metro 四種樣式待移植）。",
                    )
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
