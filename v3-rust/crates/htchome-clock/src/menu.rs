//! 右鍵選單與 menu bar 選單（對應原版各主視窗 `Window.ContextMenu` 與 tray 選單）。
//!
//! 右鍵選單本身以原生 NSMenu 彈出（[`crate::platform::pop_up_context_menu`]，
//! 可超出小尺寸 widget 視窗、含子選單與勾選狀態）；點選結果經命令佇列
//! 回到 GPUI 主迴圈，由 [`execute_context_command`] 執行，行為真的生效：
//! Demo 寫入 `SharedState.demo` 供天氣動畫消費、Refresh 遞增
//! `refresh_generation`、ShowForecast/Pin/TopMost 切換設定並存檔套用、
//! Options 開啟 Options 視窗、Close 存檔後結束程式（原版關閉主視窗）。

use std::collections::VecDeque;
use std::sync::Mutex;

use gpui::{App, Entity, Menu, MenuItem, actions};
use htchome_core::settings::ClockStyle;

use crate::platform::{
    ALL_STYLES, DemoKind, SharedState, apply_main_window_behavior, style_has_weather, style_label,
    style_window_size,
};

/// 右鍵選單命令（原生 NSMenu 回呼產生，GPUI 主迴圈消費）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenuCommand {
    Demo(DemoKind),
    Refresh,
    ToggleForecast,
    TogglePin,
    ToggleTopMost,
    OpenOptions,
    /// 開啟 Options 並切到 About 分類（Windows 系統匣選單）。
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    OpenAbout,
    /// 切換樣式（Windows 系統匣選單樣式子選單）。
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    SwitchStyle(ClockStyle),
    Close,
}

static CONTEXT_COMMANDS: Mutex<VecDeque<ContextMenuCommand>> = Mutex::new(VecDeque::new());

pub fn push_context_command(command: ContextMenuCommand) {
    if let Ok(mut queue) = CONTEXT_COMMANDS.lock() {
        queue.push_back(command);
    }
}

pub fn drain_context_commands() -> Vec<ContextMenuCommand> {
    match CONTEXT_COMMANDS.lock() {
        Ok(mut queue) => queue.drain(..).collect(),
        Err(_) => Vec::new(),
    }
}

/// 執行右鍵選單 / menu bar 命令。`shared` 為共用狀態 entity。
pub fn execute_context_command(
    command: ContextMenuCommand,
    shared: &Entity<SharedState>,
    cx: &mut App,
) {
    match command {
        ContextMenuCommand::Demo(kind) => {
            shared.update(cx, |state, cx| {
                state.request_demo(kind);
                cx.notify();
            });
        }
        ContextMenuCommand::Refresh => {
            shared.update(cx, |state, cx| {
                state.request_refresh();
                cx.notify();
            });
        }
        ContextMenuCommand::ToggleForecast => {
            let (settings, main_window) = shared.update(cx, |state, cx| {
                state.settings.show_forecast = !state.settings.show_forecast;
                let _ = state.save();
                cx.notify();
                (state.settings.clone(), state.main_window)
            });
            if let Some(handle) = main_window {
                let _ = handle.update(cx, |_, window, _| {
                    window.resize(style_window_size(&settings));
                });
            }
            refresh_app_menus(shared, cx);
        }
        ContextMenuCommand::TogglePin | ContextMenuCommand::ToggleTopMost => {
            let (settings, main_window) = shared.update(cx, |state, cx| {
                if command == ContextMenuCommand::TogglePin {
                    state.settings.common.pin = !state.settings.common.pin;
                } else {
                    state.settings.common.top_most = !state.settings.common.top_most;
                }
                let _ = state.save();
                cx.notify();
                (state.settings.clone(), state.main_window)
            });
            if let Some(handle) = main_window {
                let _ = handle.update(cx, |_, window, _| {
                    apply_main_window_behavior(window, &settings, true);
                });
            }
            refresh_app_menus(shared, cx);
        }
        ContextMenuCommand::OpenOptions => {
            crate::open_options_window(shared, cx);
        }
        ContextMenuCommand::OpenAbout => {
            shared.update(cx, |state, _| {
                state.options_tab_request = Some("about");
            });
            crate::open_options_window(shared, cx);
        }
        ContextMenuCommand::SwitchStyle(style) => {
            switch_style(style, shared, cx);
        }
        ContextMenuCommand::Close => {
            crate::quit_app(shared, cx);
        }
    }
}

actions!(
    htchome_clock,
    [
        OpenOptions,
        RefreshWeather,
        ToggleForecastBar,
        TogglePinItem,
        ToggleTopMostItem,
        DemoClouds,
        DemoLightning,
        DemoSnow,
        DemoRain,
        CloseWidget,
        StyleSense4FlipClock,
        StyleSense4WideFlipClock,
        StyleGlassFlipClock,
        StyleGlassWideFlipClock,
        StyleHyperGlassFlipClock,
        StyleHyperGlassWideFlipClock,
        StyleFlipClock,
        StyleFlipClockNoWeather,
        StyleModernFlipClock,
        StyleWideFlipClock,
        StyleAnalogClockBig,
        StyleAnalogClockSmall,
        StyleDualClock
    ]
);

/// 經 menu bar 切換樣式：存檔並重開主視窗（與 Options 樣式選擇相同機制）。
pub fn switch_style(style: ClockStyle, shared: &Entity<SharedState>, cx: &mut App) {
    let changed = shared.update(cx, |state, cx| {
        if state.settings.style == style {
            return false;
        }
        state.settings.style = style;
        state.clear_style_override();
        // 原版切到 Modern/Wide/Sense4 且有地點時自動開啟預報列。
        if matches!(
            style,
            ClockStyle::ModernFlipClock
                | ClockStyle::WideFlipClock
                | ClockStyle::Sense4FlipClock
                | ClockStyle::Sense4WideFlipClock
                | ClockStyle::GlassFlipClock
                | ClockStyle::GlassWideFlipClock
                | ClockStyle::HyperGlassFlipClock
                | ClockStyle::HyperGlassWideFlipClock
        ) && state
            .settings
            .location_code
            .as_deref()
            .is_some_and(|code| !code.is_empty())
        {
            state.settings.show_forecast = true;
        }
        let _ = state.save();
        state.request_refresh();
        cx.notify();
        true
    });
    if changed {
        crate::reopen_main_window(shared, cx);
    }
}

/// 註冊 menu bar 選單動作（只呼叫一次；勾選狀態以 [`refresh_app_menus`] 更新）。
/// 原版 Windows 無 menu bar，此為 macOS 等效入口（widget 無邊框時仍可操作）。
pub fn register_app_menu_actions(shared: &Entity<SharedState>, cx: &mut App) {
    let s = shared.clone();
    cx.on_action(move |_: &OpenOptions, cx| {
        execute_context_command(ContextMenuCommand::OpenOptions, &s, cx)
    });
    let s = shared.clone();
    cx.on_action(move |_: &RefreshWeather, cx| {
        execute_context_command(ContextMenuCommand::Refresh, &s, cx)
    });
    let s = shared.clone();
    cx.on_action(move |_: &ToggleForecastBar, cx| {
        execute_context_command(ContextMenuCommand::ToggleForecast, &s, cx)
    });
    let s = shared.clone();
    cx.on_action(move |_: &TogglePinItem, cx| {
        execute_context_command(ContextMenuCommand::TogglePin, &s, cx)
    });
    let s = shared.clone();
    cx.on_action(move |_: &ToggleTopMostItem, cx| {
        execute_context_command(ContextMenuCommand::ToggleTopMost, &s, cx)
    });
    for (kind, register) in [
        (DemoKind::Clouds, 0),
        (DemoKind::Lightning, 1),
        (DemoKind::Snow, 2),
        (DemoKind::Rain, 3),
    ] {
        let s = shared.clone();
        match register {
            0 => {
                cx.on_action(move |_: &DemoClouds, cx| {
                    execute_context_command(ContextMenuCommand::Demo(kind), &s, cx)
                });
            }
            1 => {
                cx.on_action(move |_: &DemoLightning, cx| {
                    execute_context_command(ContextMenuCommand::Demo(kind), &s, cx)
                });
            }
            2 => {
                cx.on_action(move |_: &DemoSnow, cx| {
                    execute_context_command(ContextMenuCommand::Demo(kind), &s, cx)
                });
            }
            _ => {
                cx.on_action(move |_: &DemoRain, cx| {
                    execute_context_command(ContextMenuCommand::Demo(kind), &s, cx)
                });
            }
        }
    }
    let s = shared.clone();
    cx.on_action(move |_: &CloseWidget, cx| {
        execute_context_command(ContextMenuCommand::Close, &s, cx)
    });
    macro_rules! style_action {
        ($action:ty, $style:expr) => {{
            let s = shared.clone();
            cx.on_action(move |_: &$action, cx| switch_style($style, &s, cx));
        }};
    }
    style_action!(StyleSense4FlipClock, ClockStyle::Sense4FlipClock);
    style_action!(StyleSense4WideFlipClock, ClockStyle::Sense4WideFlipClock);
    style_action!(StyleGlassFlipClock, ClockStyle::GlassFlipClock);
    style_action!(StyleGlassWideFlipClock, ClockStyle::GlassWideFlipClock);
    style_action!(StyleHyperGlassFlipClock, ClockStyle::HyperGlassFlipClock);
    style_action!(
        StyleHyperGlassWideFlipClock,
        ClockStyle::HyperGlassWideFlipClock
    );
    style_action!(StyleFlipClock, ClockStyle::FlipClock);
    style_action!(StyleFlipClockNoWeather, ClockStyle::FlipClockNoWeather);
    style_action!(StyleModernFlipClock, ClockStyle::ModernFlipClock);
    style_action!(StyleWideFlipClock, ClockStyle::WideFlipClock);
    style_action!(StyleAnalogClockBig, ClockStyle::AnalogClockBig);
    style_action!(StyleAnalogClockSmall, ClockStyle::AnalogClockSmall);
    style_action!(StyleDualClock, ClockStyle::DualClock);
    // macOS 慣例快捷鍵：Cmd+, 開 Options、Cmd+Q 結束。
    cx.bind_keys([
        gpui::KeyBinding::new("cmd-,", OpenOptions, None),
        gpui::KeyBinding::new("cmd-q", CloseWidget, None),
    ]);
    refresh_app_menus(shared, cx);
}

/// 依目前設定重設 menu bar 選單（勾選狀態、Demo/Refresh 是否顯示）。
pub fn refresh_app_menus(shared: &Entity<SharedState>, cx: &mut App) {
    let settings = shared.read(cx).settings.clone();
    // Windows 系統匣選單以設定快照建立勾選狀態，同步最新設定。
    crate::platform::update_menu_settings(&settings);
    let lang = settings.common.language.clone();
    let tr = htchome_ui::settings_ui::tr;
    let mut widget_items = Vec::new();
    if style_has_weather(settings.style) {
        widget_items.push(MenuItem::submenu(
            Menu::new(tr(&lang, "Demo", "示範")).items([
                MenuItem::action(tr(&lang, "Clouds", "雲"), DemoClouds),
                MenuItem::action(tr(&lang, "Lightning", "閃電"), DemoLightning),
                MenuItem::action(tr(&lang, "Snow", "雪"), DemoSnow),
                MenuItem::action(tr(&lang, "Rain", "雨"), DemoRain),
            ]),
        ));
        widget_items.push(MenuItem::action(
            tr(&lang, "Refresh", "重新整理"),
            RefreshWeather,
        ));
        widget_items.push(
            MenuItem::action(
                tr(&lang, "Show forecast bar", "顯示預報列"),
                ToggleForecastBar,
            )
            .checked(settings.show_forecast),
        );
        widget_items.push(MenuItem::separator());
    }
    let style_items: Vec<MenuItem> = ALL_STYLES
        .iter()
        .map(|style| {
            let item = match style {
                ClockStyle::Sense4FlipClock => {
                    MenuItem::action(style_label(*style), StyleSense4FlipClock)
                }
                ClockStyle::Sense4WideFlipClock => {
                    MenuItem::action(style_label(*style), StyleSense4WideFlipClock)
                }
                ClockStyle::GlassFlipClock => {
                    MenuItem::action(style_label(*style), StyleGlassFlipClock)
                }
                ClockStyle::GlassWideFlipClock => {
                    MenuItem::action(style_label(*style), StyleGlassWideFlipClock)
                }
                ClockStyle::HyperGlassFlipClock => {
                    MenuItem::action(style_label(*style), StyleHyperGlassFlipClock)
                }
                ClockStyle::HyperGlassWideFlipClock => {
                    MenuItem::action(style_label(*style), StyleHyperGlassWideFlipClock)
                }
                ClockStyle::FlipClock => MenuItem::action(style_label(*style), StyleFlipClock),
                ClockStyle::FlipClockNoWeather => {
                    MenuItem::action(style_label(*style), StyleFlipClockNoWeather)
                }
                ClockStyle::ModernFlipClock => {
                    MenuItem::action(style_label(*style), StyleModernFlipClock)
                }
                ClockStyle::WideFlipClock => {
                    MenuItem::action(style_label(*style), StyleWideFlipClock)
                }
                ClockStyle::AnalogClockBig => {
                    MenuItem::action(style_label(*style), StyleAnalogClockBig)
                }
                ClockStyle::AnalogClockSmall => {
                    MenuItem::action(style_label(*style), StyleAnalogClockSmall)
                }
                ClockStyle::DualClock => MenuItem::action(style_label(*style), StyleDualClock),
            };
            item.checked(settings.style == *style)
        })
        .collect();
    widget_items.push(MenuItem::submenu(
        Menu::new(tr(&lang, "Style", "樣式")).items(style_items),
    ));
    widget_items.push(MenuItem::separator());
    widget_items.push(
        MenuItem::action(tr(&lang, "Pin", "釘選"), TogglePinItem).checked(settings.common.pin),
    );
    widget_items.push(
        MenuItem::action(
            tr(&lang, "Show on top of all windows", "顯示在所有視窗最上層"),
            ToggleTopMostItem,
        )
        .checked(settings.common.top_most),
    );
    cx.set_menus([
        Menu::new("HTC Home Clock").items([
            MenuItem::action(tr(&lang, "Options…", "設定⋯"), OpenOptions),
            MenuItem::separator(),
            MenuItem::action(tr(&lang, "Close", "關閉"), CloseWidget),
        ]),
        Menu::new("Widget").items(widget_items),
    ]);
}
