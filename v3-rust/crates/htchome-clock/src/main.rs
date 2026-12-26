//! HTC Home Clock widget（Rust + GPUI 重寫）。
//!
//! 8 種時鐘樣式：FlipClock（本檔 [`FlipClockView`] + [`animation`] 翻頁/
//! 天氣動畫/音效）與其他 7 種（[`styles::StyledClockView`]：
//! Modern/Wide/Sense4/FlipClockNoWeather/AnalogBig/AnalogSmall/Dual）。
//! 共通行為：Options 視窗（[`options`]）、右鍵選單與 menu bar 選單
//! （[`menu`]）、置頂/Pin/透明度/縮放/位置記憶/開機啟動/menu bar 圖示/
//! `-c` 自訂 config（[`platform`]）。設定以 [`platform::SharedState`]
//! 為準，各 view 觀察其變更即時套用；樣式切換重開主視窗
//! （[`reopen_main_window`]）。
//!
//! 字型差異（保留各工作線原碼）：FlipClock 用 Droid Sans，
//! 其他 7 種樣式用 Droid Sans Mono Light。
//!
//! 尚未實作（見 PARITY.md）：FlipTab 3D 翻頁（2D 近似）、
//!
//! 類比 LoadAnim、更新伺服器。天氣供應商 OpenMeteo/MSN/Wttr 皆已實作。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod animation;
mod menu;
mod options;
mod platform;
mod styles;

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Datelike, FixedOffset, Local, Timelike, Utc};
use gpui::{
    App, Bounds, Context, Entity, MouseButton, ObjectFit, SharedString, Subscription,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, img,
    point, prelude::*, px, rgb, rgba, size,
};
use gpui_platform::application;
use htchome_core::providers::provider_by_name;
use htchome_core::settings::{
    ClockSettings, ClockStyle, DisplayRect, clamp_scale, display_index_for_window,
    display_location_name, guard_window_origin, restore_window_origin,
};
use htchome_core::weather::{LocationData, WeatherData};
use htchome_ui::{Assets, embedded_fonts};

use menu::{drain_context_commands, execute_context_command};
use options::OptionsView;
use platform::{
    CliOptions, DemoKind, OptionsKind, SharedState, TrayCommand, apply_main_window_behavior,
    apply_main_window_behavior_without_alpha, drain_tray_commands, launch_widget, options_kind,
    pop_up_context_menu, style_window_size, sync_dock_icon, sync_status_item,
};

fn demo_weather(kind: DemoKind) -> animation::DemoWeather {
    match kind {
        DemoKind::Clouds => animation::DemoWeather::Clouds,
        DemoKind::Lightning => animation::DemoWeather::Lightning,
        DemoKind::Snow => animation::DemoWeather::Snow,
        DemoKind::Rain => animation::DemoWeather::Rain,
    }
}

/// 天氣快取讀取（原版啟動載入 `Clock.Weather.data` 先顯示再背景更新）。
pub(crate) fn load_weather_cache(path: &Path) -> Option<WeatherData> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// 天氣快取寫入（原子寫入：暫存檔 + rename）。
pub(crate) fn save_weather_cache(path: &Path, weather: &WeatherData) {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(dir);
        }
    }
    if let Ok(text) = serde_json::to_string_pretty(weather) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

/// FlipClock 資訊區幾何（設計單位，weather_area 座標）。
/// weather_area top = root pt15 + 牌 mt-16 + 牌高142 = 141，
/// 底版底 = 15 + 185 = 200，故底版底在 weather_area 座標
/// 為 59（weather_area 高72，底13在底版外）。
/// 前版右欄靠 GPUI 預設行高（約字級1.4倍）累積：日期
/// 14 行高約20 + mb7 + 溫度 mt-4 + 溫度34 行高約49，
/// 自 top-8 起算溫度盒底約64、墨跡底約56（距底版底僅
/// 約3，使用者截圖溫度貼底）。現固定行高為原版 WPF
/// 約1.2倍並收緊邊距：溫度盒底 49、距底版底10；
/// 高低溫盒底 39；附加列 41..57 完整在底版內
/// （前版 48..72 跨底版底、濕度被底緣切半）。
#[cfg(test)]
const FLIP_BASE_BOTTOM: f32 = 59.0;
const FLIP_RIGHT_TOP: f32 = -8.0;
const FLIP_DATE_LINE_H: f32 = 18.0;
const FLIP_DATE_MB: f32 = 3.0;
const FLIP_TEMP_MT: f32 = -8.0;
const FLIP_TEMP_LINE_H: f32 = 44.0;
const FLIP_HL_MT: f32 = 3.0;
const FLIP_HL_LINE_H: f32 = 16.0;
const FLIP_DETAIL_TOP: f32 = 43.0;
const FLIP_DETAIL_H: f32 = 16.0;
/// 預報列高76；內容 = 星期行高14 + 圖示50/mt-4 +
/// 高低溫行高15/mt-8 = 67，置中後上下各留4.5。
const FLIP_FORECAST_H: f32 = 76.0;
#[cfg(test)]
const FLIP_FORECAST_CONTENT_H: f32 =
    14.0 * styles::INFO_TEXT_SCALE + (50.0 - 4.0) + (15.0 * styles::INFO_TEXT_SCALE - 8.0);

struct FlipClockView {
    shared: Entity<SharedState>,
    weather: Option<WeatherData>,
    weather_error: Option<String>,
    anim: animation::AnimState,
    hovered: bool,
    frame_stats: animation::FrameStats,
    last_refresh_generation: u64,
    last_demo_generation: u64,
    last_show_forecast: bool,
    weather_cache_path: PathBuf,
    /// 關閉時儲存天氣快取（原版 CloseItemClick / 視窗關閉存 Clock.Weather.data）。
    _release_sub: Subscription,
}

impl FlipClockView {
    fn new(shared: Entity<SharedState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (settings, weather_cache_path, initial_demo) = {
            let state = shared.read(cx);
            (
                state.settings.clone(),
                state.config.weather_cache_path(),
                state.demo,
            )
        };
        let now = display_now(&settings);
        let mut anim = animation::AnimState::new_at(&settings, now.hour(), now.minute());
        // 原版啟動時載入天氣快取先顯示（不播音效），再背景更新。
        let cached_weather = load_weather_cache(&weather_cache_path);
        if let Some(cached) = &cached_weather {
            let mut quiet = settings.clone();
            quiet.enable_sounds = false;
            anim.set_weather_state(
                animation::weather_state_for_sky_code(cached.current.sky_code),
                &quiet,
            );
        }
        // 啟動即觸發的 Demo（--demo / HTCHOME_DEMO）可能在 view 建立前寫入。
        let mut last_demo_generation = 0;
        if let Some(demo) = initial_demo {
            anim.start_demo(demo_weather(demo.kind));
            last_demo_generation = demo.generation;
        }
        let cache_path_for_release = weather_cache_path.clone();
        let release_sub = cx.on_release(move |view: &mut Self, _cx| {
            if let Some(weather) = &view.weather {
                save_weather_cache(&cache_path_for_release, weather);
            }
        });

        // 每秒更新時間顯示（原版 clockTimer；時/分變更由 AnimState 觸發翻頁）。
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        // 動畫幀驅動：render 時若翻頁/天氣動畫播放中，以
        // window.request_animation_frame() 請求下一幀（GPUI 以
        // CADisplayLink 對齊 vsync）。前版 16ms sleep ticker 與
        // 144Hz 顯示器錯位，實測幀間隔被量化為 3 個 vsync
        // （20.82ms、約 53fps，見 PARITY.md）；改 display link 後
        // 每個 vsync 都可出幀。動畫起始由每秒 timer / 設定觀察 /
        // Demo 的 notify 觸發首幀，之後 render 自行鏈式請求，
        // 靜止時不請求、不空轉。
        // 設定變更（Options 套用 / 選單切換 / Demo / Refresh）即時反應。
        // 透明度由動畫容器處理，此處套用視窗行為時不設 NSWindow alpha。
        cx.observe_in(&shared, window, |this, shared, window, cx| {
            let (settings, refresh_generation, demo) = {
                let state = shared.read(cx);
                (state.settings.clone(), state.refresh_generation, state.demo)
            };
            apply_main_window_behavior_without_alpha(window, &settings, this.hovered);
            if settings.show_forecast != this.last_show_forecast {
                this.last_show_forecast = settings.show_forecast;
                this.anim.forecast_generation += 1;
            }
            if refresh_generation != this.last_refresh_generation {
                this.last_refresh_generation = refresh_generation;
                this.spawn_fetch_weather(cx);
            }
            if let Some(demo) = demo {
                if demo.generation != this.last_demo_generation {
                    this.last_demo_generation = demo.generation;
                    this.anim.start_demo(demo_weather(demo.kind));
                }
            }
            cx.notify();
        })
        .detach();

        // 天氣定時更新（間隔依設定，迴圈每輪重讀）。
        let shared_for_timer = shared.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let interval_minutes = {
                    let mut minutes = 20.0;
                    let _ = this.update(cx, |_, cx| {
                        minutes = shared_for_timer.read(cx).settings.refresh_interval;
                    });
                    minutes.max(1.0)
                };
                cx.background_executor()
                    .timer(Duration::from_secs((interval_minutes * 60.0) as u64))
                    .await;
                if this
                    .update(cx, |this, cx| this.spawn_fetch_weather(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let mut view = Self {
            shared,
            weather: cached_weather,
            weather_error: None,
            anim,
            hovered: false,
            frame_stats: animation::FrameStats::from_env(),
            last_refresh_generation: 0,
            last_demo_generation,
            last_show_forecast: settings.show_forecast,
            weather_cache_path,
            _release_sub: release_sub,
        };
        view.spawn_fetch_weather(cx);
        view
    }

    fn spawn_fetch_weather(&mut self, cx: &mut Context<Self>) {
        let settings = self.shared.read(cx).settings.clone();
        if !settings.show_weather {
            self.anim.refreshing = false;
            return;
        }
        let has_location = settings
            .location_code
            .as_deref()
            .is_some_and(|c| !c.is_empty());
        if has_location {
            self.anim.refreshing = true;
        }
        let cache_path = self.weather_cache_path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { fetch_weather(&settings) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.anim.refreshing = false;
                match result {
                    Ok(data) => {
                        // 原版更新後存快取並 SetWeatherState（動畫+音效）。
                        save_weather_cache(&cache_path, &data);
                        let settings = view.shared.read(cx).settings.clone();
                        view.anim.set_weather_state(
                            animation::weather_state_for_sky_code(data.current.sky_code),
                            &settings,
                        );
                        view.weather = Some(data);
                        view.weather_error = None;
                    }
                    Err(message) => view.weather_error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 展開/收合預報（原版 WeatherIconMouseLeftButtonUp / ForecastItemClick：
    /// 0.3s 高度動畫、儲存 ShowForecast；收合至 210（有附加資訊）或 200）。
    fn toggle_forecast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.shared.update(cx, |state, cx| {
            state.settings.show_forecast = !state.settings.show_forecast;
            let _ = state.save();
            cx.notify();
            state.settings.clone()
        });
        self.last_show_forecast = settings.show_forecast;
        self.anim.forecast_generation += 1;
        if settings.show_forecast {
            window.resize(style_window_size(&settings));
        } else {
            // 收合動畫播完才縮小視窗（原版 Storyboard 完成後調整高度）。
            let generation = self.anim.forecast_generation;
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let _ = this.update_in(cx, |view, window, cx| {
                    let settings = view.shared.read(cx).settings.clone();
                    if view.anim.forecast_generation == generation && !settings.show_forecast {
                        window.resize(style_window_size(&settings));
                    }
                });
            })
            .detach();
        }
        menu::refresh_app_menus(&self.shared, cx);
        cx.notify();
    }

    fn forecast_row(&self, scale: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div()
            .relative()
            .w(px(300.0 * scale))
            .h(px(FLIP_FORECAST_H * scale))
            .bg(rgba(0x00000066))
            .rounded(px(12.0 * scale)); // 四角圓角（原僅下圓角，上方直角與其他樣式不一致）
        // 分隔線絕對定位於等寬欄界（75/150/225），與其他
        // 樣式預報列一致（見 styles::forecast_divider_centers）；
        // 前版流程內分隔線吃欄寬，間距與欄位不一致。
        for center in styles::forecast_divider_centers(300.0, 4) {
            row = row.child(
                div()
                    .absolute()
                    .left(px((center - 0.5) * scale))
                    .top(px(0.0))
                    .w(px(1.0))
                    .h_full()
                    .bg(rgba(0x5e5e5ecc)),
            );
        }
        // 原版 ForecastPanel 依序填入 ForecastList[1..=4]（明天起四天）；
        // ForecastItem.Order（1,3,0,2）只決定圖示翻轉動畫延遲，非資料順序。
        for slot in 0..4usize {
            let index = slot + 1;
            let day = self
                .weather
                .as_ref()
                .and_then(|w| w.forecast_list.get(index));
            let label = if slot == 0 {
                "明天".to_string()
            } else {
                weekday_label(index)
            };
            let mut cell = div()
                .id(SharedString::from(format!("forecast-{slot}")))
                .absolute()
                .left(px(75.0 * slot as f32 * scale))
                .top(px(0.0))
                .w(px(75.0 * scale))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_color(rgb(0xd3d3d3))
                .cursor_pointer()
                .child(
                    div()
                        .text_size(px(11.0 * scale * styles::INFO_TEXT_SCALE))
                        .line_height(px(14.0 * scale * styles::INFO_TEXT_SCALE))
                        .child(label),
                );
            match day {
                Some(day) => {
                    let tooltip = format!("{}\n點擊開啟預報網頁", day.text);
                    let url = day.url.clone();
                    cell = cell
                        .tooltip(animation::tooltip_view(tooltip))
                        .on_click(cx.listener(move |_this, _event, _window, cx| {
                            if let Some(url) = url.as_deref().filter(|u| !u.is_empty()) {
                                cx.open_url(url);
                            }
                        }))
                        .child(animation::forecast_icon_fade(
                            div().mt(px(-4.0 * scale)).child(
                                img(SharedString::from(format!(
                                    "weather/weather_{}.png",
                                    day.sky_code
                                )))
                                .w(px(50.0 * scale))
                                .h(px(50.0 * scale)),
                            ),
                            slot,
                            day.sky_code,
                        ))
                        .child(
                            div()
                                .text_size(px(12.0 * scale * styles::INFO_TEXT_SCALE))
                                .line_height(px(15.0 * scale * styles::INFO_TEXT_SCALE))
                                .mt(px(-8.0 * scale))
                                .child(format!(
                                    "{}°/{}°",
                                    day.high_temperature, day.low_temperature
                                )),
                        );
                }
                None => {
                    // 原版短預報 placeholder：無圖示、溫度 "-/-"。
                    cell = cell.child(div().h(px(50.0 * scale))).child(
                        div()
                            .text_size(px(12.0 * scale * styles::INFO_TEXT_SCALE))
                            .child("-/-"),
                    );
                }
            }
            row = row.child(cell);
        }
        row
    }
}

fn weekday_label(offset_days: usize) -> String {
    let date = Local::now().date_naive() + chrono::Duration::days(offset_days as i64);
    match date.weekday() {
        chrono::Weekday::Mon => "週一",
        chrono::Weekday::Tue => "週二",
        chrono::Weekday::Wed => "週三",
        chrono::Weekday::Thu => "週四",
        chrono::Weekday::Fri => "週五",
        chrono::Weekday::Sat => "週六",
        chrono::Weekday::Sun => "週日",
    }
    .to_string()
}

/// 常用時區標準偏移（小時）。未處理 DST；未知 id 回傳 None（用系統時間）。
/// 優先以 styles 的 zoneinfo TZif 計算（含 DST），此表為後備。
fn time_zone_offset_hours(id: &str) -> Option<f64> {
    Some(match id {
        "UTC" => 0.0,
        "Asia/Taipei" | "Asia/Shanghai" | "Asia/Hong_Kong" | "Asia/Singapore" | "Asia/Manila"
        | "Asia/Kuala_Lumpur" | "Australia/Perth" => 8.0,
        "Asia/Tokyo" | "Asia/Seoul" => 9.0,
        "Asia/Bangkok" | "Asia/Jakarta" | "Asia/Ho_Chi_Minh" => 7.0,
        "Asia/Kolkata" => 5.5,
        "Asia/Dubai" => 4.0,
        "Asia/Karachi" => 5.0,
        "Asia/Dhaka" => 6.0,
        "Australia/Sydney" => 10.0,
        "Pacific/Auckland" => 12.0,
        "Europe/London" => 0.0,
        "Europe/Paris" | "Europe/Berlin" | "Europe/Madrid" | "Europe/Rome" => 1.0,
        "Europe/Moscow" | "Europe/Istanbul" => 3.0,
        "Africa/Cairo" | "Africa/Johannesburg" | "Asia/Jerusalem" => 2.0,
        "America/New_York" | "America/Toronto" => -5.0,
        "America/Chicago" | "America/Mexico_City" => -6.0,
        "America/Denver" => -7.0,
        "America/Los_Angeles" | "America/Vancouver" => -8.0,
        "America/Anchorage" => -9.0,
        "Pacific/Honolulu" => -10.0,
        "America/Sao_Paulo" | "America/Argentina/Buenos_Aires" => -3.0,
        _ => return None,
    })
}

/// Widget 顯示時區的 UTC 偏移（分鐘）：自訂時區時以第一時區為準
/// （zoneinfo 含 DST，後備常用偏移表），否則系統本地偏移。
/// 供顯示時間與供應商 `base_utc_offset_minutes`（日/夜圖示）共用。
fn widget_utc_offset_minutes(settings: &ClockSettings) -> i32 {
    if settings.use_custom_time {
        if let Some(offset) =
            styles::zone_offset(&settings.first_time_zone_id, Utc::now().timestamp())
        {
            return offset.local_minus_utc() / 60;
        }
        if let Some(hours) = time_zone_offset_hours(&settings.first_time_zone_id) {
            return (hours * 60.0) as i32;
        }
    }
    Local::now().offset().local_minus_utc() / 60
}

/// 目前顯示時間：非系統時間時依第一時區偏移換算（原版 baseUtcOffset 做法）。
fn display_now(settings: &ClockSettings) -> DateTime<FixedOffset> {
    if settings.use_custom_time {
        let minutes = widget_utc_offset_minutes(settings);
        if let Some(offset) = FixedOffset::east_opt(minutes * 60) {
            return Utc::now().with_timezone(&offset);
        }
    }
    Local::now().fixed_offset()
}

fn fetch_weather(settings: &ClockSettings) -> Result<WeatherData, String> {
    let code = settings
        .location_code
        .clone()
        .filter(|code| !code.is_empty())
        .ok_or_else(|| "尚未設定地點".to_string())?;
    let provider = provider_by_name(&settings.provider);
    let location = LocationData {
        code,
        ..LocationData::default()
    };
    provider
        .get_weather_report(
            &settings.common.language,
            &location,
            settings.temp_scale,
            settings.wind_speed_scale,
            widget_utc_offset_minutes(settings),
        )
        .map_err(|e| e.to_string())
}

impl Render for FlipClockView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.shared.read(cx).settings.clone();
        let scale = clamp_scale(settings.common.scale) as f32;
        let now = display_now(&settings);
        let (hour, is_pm) = animation::display_hour(now.hour(), settings.time_format);
        let minute = now.minute();
        self.anim.observe_time(hour, minute);
        // observe_time 可能在本幀啟動翻頁（分鐘/整點變更），
        // 故動畫判斷與下一幀請求須在其後，否則翻頁鏈不會啟動。
        let (fps_token, animating) = {
            let flip = self.anim.flip_playing();
            let fx = self.anim.fx_playing(&settings);
            let kind = match (flip, fx) {
                (true, true) => "flip+fx",
                (true, false) => "flip",
                (false, true) => "fx",
                (false, false) => "idle",
            };
            let token = self.frame_stats.begin_frame(
                flip || fx,
                kind,
                format!("FlipClock scale={:.2}", settings.common.scale),
            );
            (token, flip || fx)
        };
        if animating {
            window.request_animation_frame();
        }
        // 日期套用 DateFormat 設定（原版 DateTime.ToString(DateFormat)）。
        let date_label =
            animation::format_date(now, &settings.date_format, &settings.common.language);
        let has_location = settings
            .location_code
            .as_deref()
            .is_some_and(|c| !c.is_empty());
        // 原版：ShowWeather 且未設定地點時顯示 SetupLocation、隱藏 WeatherGrid。
        // 預設地點仍為臺北（既有差異，未擅自更改），清除 location_code 後生效。
        let show_setup_location = settings.show_weather && !has_location;
        let show_weather_grid = settings.show_weather && has_location;

        let (location_label, condition_label, temp_label, high_label, low_label, sky_code) =
            match (&self.weather, &self.weather_error) {
                (Some(w), _) => {
                    let today = w.forecast_list.first();
                    (
                        // 覆寫位置名稱非空時取代地區顯示名稱（僅顯示，
                        // 快取/抓取仍用選取位置）。
                        display_location_name(&settings.location_name_override, &w.location.city),
                        w.current.text.clone(),
                        // 原版 ShowFeelsLike 時主溫度改顯示體感溫度。
                        format!(
                            "{}°",
                            if settings.show_feels_like || self.anim.force_details {
                                w.feels_like
                            } else {
                                w.temperature
                            }
                        ),
                        today
                            .map(|d| format!("{}°", d.high_temperature))
                            .unwrap_or_default(),
                        today
                            .map(|d| format!("{}°", d.low_temperature))
                            .unwrap_or_default(),
                        w.current.sky_code,
                    )
                }
                (None, Some(err)) => (
                    "天氣載入失敗".to_string(),
                    err.clone(),
                    "--°".to_string(),
                    String::new(),
                    String::new(),
                    1,
                ),
                (None, None) => (
                    "載入中…".to_string(),
                    String::new(),
                    "--°".to_string(),
                    String::new(),
                    String::new(),
                    1,
                ),
            };

        // 附加資訊列：風速（wind_lvl 圖 42x36）或濕度（humidity_lvl 圖 16x16），
        // 原版兩者同開時濕度覆蓋風速；tooltip 互示另一項數值。
        let detail_element = animation::detail_panel(&settings, self.anim.force_details)
            .filter(|_| show_weather_grid)
            .map(|is_humidity| {
                let (wind_speed, humidity) = self
                    .weather
                    .as_ref()
                    .map(|w| (w.wind_speed, w.humidity))
                    .unwrap_or((0, 0));
                let wind_label = format!("{} {}", wind_speed, settings.wind_speed_scale.label());
                if is_humidity {
                    let level = animation::humidity_level(humidity);
                    div()
                        .id("humidity-panel")
                        .flex()
                        .items_center()
                        .justify_start()
                        .tooltip(animation::tooltip_view(format!(
                            "濕度: {humidity}%\n風速: {wind_label}"
                        )))
                        .child(
                            img(SharedString::from(format!(
                                "weather/humidity_lvl{level}.png"
                            )))
                            .w(px(19.0 * scale))
                            .h(px(19.0 * scale))
                            .mr(px(3.0 * scale)),
                        )
                        .child(
                            div()
                                .text_size(px(12.0
                                    * scale
                                    * styles::INFO_TEXT_SCALE
                                    * styles::DETAIL_TEXT_SCALE))
                                .line_height(px(17.0 * scale))
                                .child(format!("{humidity}%")),
                        )
                } else {
                    let level = animation::wind_level(wind_speed, settings.wind_speed_scale);
                    div()
                        .id("wind-speed-panel")
                        .flex()
                        .items_center()
                        .justify_start()
                        .tooltip(animation::tooltip_view(format!(
                            "風速: {wind_label}\n濕度: {humidity}%"
                        )))
                        .child(
                            img(SharedString::from(format!("weather/wind_lvl{level}.png")))
                                .w(px(24.0 * scale))
                                .h(px(20.0 * scale))
                                .mr(px(3.0 * scale)),
                        )
                        .child(
                            div()
                                .text_size(px(12.0
                                    * scale
                                    * styles::INFO_TEXT_SCALE
                                    * styles::DETAIL_TEXT_SCALE))
                                .line_height(px(17.0 * scale))
                                .child(wind_label),
                        )
                }
            });

        // 右側欄：日期、主溫度、高/低溫（ShowHighLow）、附加資訊列。
        let mut right_column = div()
            .absolute()
            // 原版右欄 Margin 0,118,7,0；右側留 18 避免 Windows
            // 較寬字型度量使溫度/高低溫跑出底板右緣。
            .right(px(18.0 * scale))
            .top(px(FLIP_RIGHT_TOP * scale))
            .flex()
            .flex_col()
            .items_end()
            .text_color(rgb(0xffffff))
            .child(
                div()
                    .text_size(px(14.0 * scale * styles::INFO_TEXT_SCALE))
                    .line_height(px(FLIP_DATE_LINE_H * scale))
                    .mb(px(FLIP_DATE_MB * scale))
                    .child(date_label),
            );
        if show_weather_grid {
            let mut temp_row = div()
                .flex()
                .items_start()
                .mt(px(FLIP_TEMP_MT * scale))
                .child(
                    div()
                        .text_size(px(34.0 * scale * styles::INFO_TEXT_SCALE))
                        .line_height(px(FLIP_TEMP_LINE_H * scale))
                        .child(temp_label),
                );
            if settings.show_high_low {
                temp_row = temp_row.child(
                    div()
                        .flex()
                        .flex_col()
                        .ml(px(5.0 * scale))
                        .mt(px(FLIP_HL_MT * scale))
                        .text_size(px(12.0 * scale * styles::INFO_TEXT_SCALE))
                        .line_height(px(FLIP_HL_LINE_H * scale))
                        .child(div().child(format!("H: {high_label}")))
                        .child(div().child(format!("L: {low_label}"))),
                );
            }
            right_column = right_column.child(temp_row);
            // 附加資訊改放左欄狀況下方空位（見 weather_area
            // 組裝處）；前版接在右欄高低溫下方，風速列溢出
            // 到預報列上方重疊（截圖驗證）。
        }

        // 天氣區（原版 WeatherGrid / SetupLocationTextBlock）。
        let mut weather_area = div().relative().h(px(72.0 * scale));
        if show_setup_location {
            weather_area = weather_area.child(
                div()
                    .absolute()
                    .left(px(7.0 * scale))
                    .right(px(7.0 * scale))
                    .top(px(0.0))
                    .text_size(px(14.0 * scale * styles::INFO_TEXT_SCALE))
                    .text_color(rgb(0xffffff))
                    .child("請在設定中設定您的位置"),
            );
        } else if show_weather_grid {
            weather_area = weather_area
                .child(
                    div()
                        .absolute()
                        .left(px(7.0 * scale))
                        .top(px(-6.0 * scale))
                        .flex()
                        .flex_col()
                        .text_color(rgb(0xffffff))
                        .child(
                            div()
                                .text_size(px(16.0 * scale * styles::INFO_TEXT_SCALE))
                                .child(location_label),
                        )
                        .child(
                            div()
                                .mt(px(3.0 * scale))
                                .text_size(px(13.0 * scale * styles::INFO_TEXT_SCALE))
                                .max_w(px(100.0 * scale))
                                .child(condition_label),
                        ),
                )
                .child(
                    div()
                        .id("weather-icon")
                        .absolute()
                        // 圖示 110 -> 138（+25%，中心 (150,9) 不變）。
                        .left(px(81.0 * scale))
                        .top(px(-60.0 * scale))
                        .cursor_pointer()
                        .tooltip(animation::tooltip_view(
                            if settings.show_forecast {
                                "點擊隱藏預報"
                            } else {
                                "點擊顯示預報"
                            }
                            .to_string(),
                        ))
                        .on_click(cx.listener(|this, _event, window, cx| {
                            this.toggle_forecast(window, cx);
                        }))
                        .child(
                            img(SharedString::from(format!(
                                "weather/weather_{sky_code}.png"
                            )))
                            .w(px(138.0 * scale))
                            .h(px(138.0 * scale)),
                        ),
                );
        }
        if let Some(detail) = detail_element {
            // 左欄狀況下方空位（weather_area 座標 top41、
            // 高16、底57，完整在底版底59內；前版 top48
            // 高24 跨底版底，濕度/風速被底緣切半）。
            weather_area = weather_area.child(
                div()
                    .absolute()
                    .left(px(7.0 * scale))
                    .top(px(FLIP_DETAIL_TOP * scale))
                    .h(px(FLIP_DETAIL_H * scale))
                    .flex()
                    .items_center()
                    .text_color(rgb(0xffffff))
                    .child(detail),
            );
        }
        weather_area = weather_area.child(right_column);

        let mut content = div()
            .relative()
            .w(px(300.0 * scale))
            .child(
                img("flip/base_default.png")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(300.0 * scale))
                    .h(px(185.0 * scale))
                    .object_fit(ObjectFit::Fill),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .gap(px(10.0 * scale))
                            .mt(px(-16.0 * scale))
                            .child(animation::flip_tab(
                                &mut self.anim.hour_tab,
                                false,
                                is_pm,
                                scale,
                            ))
                            .child(animation::flip_tab(
                                &mut self.anim.minute_tab,
                                false,
                                None,
                                scale,
                            )),
                    )
                    .child(weather_area),
            );
        if settings.show_weather {
            content = content.child(animation::forecast_container(
                &self.anim,
                settings.show_forecast,
                self.forecast_row(scale, cx),
                scale,
            ));
        }
        if self.anim.is_refreshing() && show_weather_grid {
            content = content.child(animation::refresh_progress_bar(scale));
        }
        // 天氣動畫 overlay（原版 WeatherFxHost 在最上層）。
        content = content.child(animation::weather_fx_overlay(&self.anim, &settings, scale));

        let shared_menu = self.shared.clone();
        let shared_hover = self.shared.clone();
        let root = div()
            .id("flip-clock-root")
            .size_full()
            .relative()
            .flex()
            .justify_center()
            .pt(px(15.0 * scale))
            // 資訊文字（日期/氣溫/地點/天氣等）套自訂字型，
            // 預設維持 Droid Sans；翻頁數字為圖片不受影響。
            .font(htchome_ui::settings_ui::info_font(
                &settings.common.language,
                &settings.common.font_family,
                "Droid Sans",
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    crate::platform::bring_to_front(window);
                    if !this.shared.read(cx).settings.common.pin {
                        crate::platform::start_window_move(window);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(
                    move |_this: &mut Self, event: &gpui::MouseDownEvent, window, cx| {
                        crate::platform::bring_to_front(window);
                        let settings = shared_menu.read(cx).settings.clone();
                        pop_up_context_menu(window, &settings, event.position);
                    },
                ),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    save_window_position(&this.shared, window, cx);
                }),
            )
            .on_hover(cx.listener(move |this, hovered, window, cx| {
                this.hovered = *hovered;
                this.anim.set_hovered(*hovered);
                let settings = shared_hover.read(cx).settings.clone();
                apply_main_window_behavior_without_alpha(window, &settings, *hovered);
                cx.notify();
            }))
            .child(animation::hover_opacity_container(
                &self.anim, &settings, content,
            ));
        self.frame_stats.end_frame(fps_token);
        root
    }
}

/// GPUI 螢幕清單 → 平台無關矩形（uuid + 邏輯座標）。
fn display_rects(displays: &[std::rc::Rc<dyn gpui::PlatformDisplay>]) -> Vec<DisplayRect> {
    displays
        .iter()
        .map(|display| {
            let b = display.bounds();
            DisplayRect {
                uuid: display
                    .uuid()
                    .map(|uuid| uuid.to_string())
                    .unwrap_or_default(),
                left: b.origin.x.as_f32() as f64,
                top: b.origin.y.as_f32() as f64,
                width: b.size.width.as_f32() as f64,
                height: b.size.height.as_f32() as f64,
            }
        })
        .collect()
}

/// 拖曳結束/關閉時記憶位置（原版 WindowMouseLeftButtonUp 存 Left/Top）。
pub(crate) fn save_window_position(shared: &Entity<SharedState>, window: &Window, cx: &mut App) {
    let bounds = window.bounds();
    let origin = bounds.origin;
    // 一併記錄所在螢幕（穩定 uuid + 螢幕內相對偏移），供下次啟動
    // 還原到同一螢幕；只存絕對座標時 GPUI Windows 開窗預設主螢幕，
    // bounds 中心不在主螢幕會被改用主螢幕 default_bounds（見
    // htchome_core::settings::restore_window_origin 說明）。
    let displays = cx.displays();
    let rects = display_rects(&displays);
    let monitor = display_index_for_window(
        &rects,
        origin.x.as_f32() as f64,
        origin.y.as_f32() as f64,
        bounds.size.width.as_f32() as f64,
        bounds.size.height.as_f32() as f64,
    )
    .map(|index| rects[index].clone());
    shared.update(cx, |state, _| {
        state.settings.common.left = origin.x.as_f32() as f64;
        state.settings.common.top = origin.y.as_f32() as f64;
        if let Some(monitor) = monitor {
            if !monitor.uuid.is_empty() {
                state.settings.common.monitor_rel_left =
                    Some(origin.x.as_f32() as f64 - monitor.left);
                state.settings.common.monitor_rel_top =
                    Some(origin.y.as_f32() as f64 - monitor.top);
                state.settings.common.monitor_uuid = monitor.uuid;
            }
        }
        let _ = state.save();
    });
}

/// 主視窗初始位置與所在螢幕：已記憶螢幕/位置優先，
/// 螢幕不存在或座標超出所有螢幕時置中主螢幕。
/// 必須回傳 DisplayId 並傳入 WindowOptions.display_id——
/// GPUI Windows 未指定 display 時預設主螢幕，副螢幕 bounds
/// 會被丟棄改用主螢幕 default_bounds（多螢幕還原失敗根因）。
fn main_window_bounds(
    settings: &ClockSettings,
    cx: &App,
) -> (Bounds<gpui::Pixels>, Option<gpui::DisplayId>) {
    let window_size = style_window_size(settings);
    let displays = cx.displays();
    let rects = display_rects(&displays);
    if let Some((index, x, y)) = restore_window_origin(
        &settings.common,
        &rects,
        window_size.width.as_f32() as f64,
        window_size.height.as_f32() as f64,
    ) {
        return (
            Bounds::new(point(px(x as f32), px(y as f32)), window_size),
            Some(displays[index].id()),
        );
    }
    (Bounds::centered(None, window_size, cx), None)
}

/// 主視窗 root view 包裝：open_window 的 root 型別固定，
/// 以 AnyView 承載各樣式 view（FlipClock / 其他 8 種樣式）。
/// root 套 App 預設字體 fallback 鏈（依語言，見 htchome-ui
/// default_font，不含自訂字型）；時鐘資訊文字由各樣式 root
/// 以 info_font 套用自訂字型，翻頁數字為圖片、不受影響。
struct ClockRootView {
    view: gpui::AnyView,
    shared: Entity<SharedState>,
}

impl Render for ClockRootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let common = self.shared.read(cx).settings.common.clone();
        div()
            .size_full()
            .font(htchome_ui::settings_ui::default_font(&common.language, ""))
            .child(self.view.clone())
    }
}

/// 依目前樣式開啟主視窗（無邊框透明、不可 resize、Pin 時不可拖）。
/// open_window 為非同步 Task，完成後才把 handle 寫回 SharedState 並套用行為。
pub fn open_main_window(shared: &Entity<SharedState>, cx: &mut App) {
    let settings = shared.read(cx).settings.clone();
    let (bounds, display_id) = main_window_bounds(&settings, cx);
    let shared_for_view = shared.clone();
    let style = settings.style;
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            titlebar: Some(TitlebarOptions {
                title: Some("HTC Home Clock".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            is_resizable: false,
            is_minimizable: false,
            is_movable: !settings.common.pin,
            app_owns_titlebar_drag: true,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        move |window, cx| {
            let shared_for_close = shared_for_view.clone();
            window.on_window_should_close(cx, move |window, cx| {
                save_window_position(&shared_for_close, window, cx);
                true
            });
            let view: gpui::AnyView = match style {
                ClockStyle::FlipClock => cx
                    .new(|cx| FlipClockView::new(shared_for_view.clone(), window, cx))
                    .into(),
                other => cx
                    .new(|cx| {
                        styles::StyledClockView::new(shared_for_view.clone(), other, window, cx)
                    })
                    .into(),
            };
            cx.new(|_| ClockRootView {
                view,
                shared: shared_for_view.clone(),
            })
        },
    );
    let shared = shared.clone();
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            let any_handle: gpui::AnyWindowHandle = handle.into();
            cx.update(|cx| {
                shared.update(cx, |state, _| {
                    state.main_window = Some(any_handle);
                });
                // 滑鼠互動範圍限底版+預報列：macOS 以 50ms
                // 輪詢游標位置動態切換 ignoresMouseEvents，並以
                // 位置守衛把睡眠喚醒/螢幕重接後被系統搬移的
                // 視窗移回保存位置（Windows 走 WM_NCHITTEST，
                // update_click_through 在 Windows 為 no-op）。
                // 視窗關閉後 update 失敗即結束迴圈。
                let shared_poll = shared.clone();
                cx.spawn(async move |cx| {
                    let mut tick: u64 = 0;
                    let mut desired_origin: Option<(f64, f64)> = None;
                    let mut first_origin: Option<(f64, f64)> = None;
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(50))
                            .await;
                        tick += 1;
                        // 守衛目標每 200ms 重算（螢幕列舉含 uuid
                        // 建立，不必每輪做；拖曳保存後 200ms 內
                        // 更新，守衛偏離計時 400ms，不會誤拉回）。
                        let recompute = tick % 4 == 1;
                        let alive = cx.update(|cx| {
                            let settings = shared_poll.read(cx).settings.clone();
                            any_handle
                                .update(cx, |_, window, cx| {
                                    if recompute {
                                        let bounds = window.bounds();
                                        if first_origin.is_none() {
                                            first_origin = Some((
                                                bounds.origin.x.as_f32() as f64,
                                                bounds.origin.y.as_f32() as f64,
                                            ));
                                        }
                                        // 從未保存位置時以開窗位置
                                        // （置中）為守衛目標。
                                        desired_origin = guard_window_origin(
                                            &settings.common,
                                            &display_rects(&cx.displays()),
                                            bounds.size.width.as_f32() as f64,
                                            bounds.size.height.as_f32() as f64,
                                        )
                                        .or(first_origin);
                                    }
                                    crate::platform::update_click_through(
                                        window,
                                        &settings,
                                        desired_origin,
                                    );
                                })
                                .is_ok()
                        });
                        if !alive {
                            break;
                        }
                    }
                })
                .detach();
                let settings = shared.read(cx).settings.clone();
                let _ = any_handle.update(cx, |_, window, _| {
                    // FlipClock 透明度由動畫容器處理，避免與 NSWindow alpha 疊加。
                    if settings.style == ClockStyle::FlipClock {
                        apply_main_window_behavior_without_alpha(window, &settings, false);
                    } else {
                        apply_main_window_behavior(window, &settings, false);
                    }
                });
            });
        }
        Err(error) => {
            crate::platform::report_error(&format!("開啟主視窗失敗：{error}"));
        }
    })
    .detach();
}

/// 樣式變更後重開主視窗（原版重啟 widget；此處關閉舊視窗、開新視窗，
/// Options 視窗保持開啟）。
pub fn reopen_main_window(shared: &Entity<SharedState>, cx: &mut App) {
    let old = shared.update(cx, |state, _| state.main_window.take());
    if let Some(handle) = old {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    open_main_window(shared, cx);
    menu::refresh_app_menus(shared, cx);
}

/// 開啟 Options 視窗（已開啟則帶到前景，原版 OptionsItemClick 行為）。
pub fn open_options_window(shared: &Entity<SharedState>, cx: &mut App) {
    if let Some(handle) = shared.read(cx).options_window {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
        shared.update(cx, |state, _| state.options_window = None);
    }
    let settings = shared.read(cx).settings.clone();
    let kind: OptionsKind = options_kind(settings.style);
    // 系統設定式側邊欄版面需要較寬視窗；舊尺寸記憶值自動放大至下限。
    let width = settings.common.options_width.clamp(760.0, 1600.0) as f32;
    let height = settings.common.options_height.clamp(560.0, 1200.0) as f32;
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let shared_for_view = shared.clone();
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(
                    htchome_ui::settings_ui::tr(
                        &settings.common.language,
                        "HTC Home Settings",
                        "HTC Home 設定",
                    )
                    .into(),
                ),
                // macOS 透明標題列 + 紅綠燈內縮（Liquid Glass）；
                // Windows 用一般 WinUI 標題列。
                appears_transparent: cfg!(target_os = "macos"),
                traffic_light_position: if cfg!(target_os = "macos") {
                    Some(gpui::point(px(16.0), px(16.0)))
                } else {
                    None
                },
            }),
            is_resizable: true,
            window_min_size: Some(size(px(760.0), px(560.0))),
            // macOS Liquid Glass 毛玻璃（vibrancy）；Windows Mica 近似實色底。
            window_background: if cfg!(target_os = "macos") {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..Default::default()
        },
        move |window, cx| cx.new(|cx| OptionsView::new(shared_for_view.clone(), kind, window, cx)),
    );
    let shared = shared.clone();
    cx.spawn(async move |cx| match task.await {
        Ok(handle) => {
            cx.update(|cx| {
                shared.update(cx, |state, _| {
                    state.options_window = Some(handle.into());
                });
            });
        }
        Err(error) => {
            crate::platform::report_error(&format!("開啟 Options 視窗失敗：{error}"));
        }
    })
    .detach();
}

/// 結束程式：先存設定（含主視窗位置）再 quit（原版 Close 關閉主視窗後結束）。
pub fn quit_app(shared: &Entity<SharedState>, cx: &mut App) {
    if let Some(handle) = shared.read(cx).main_window {
        let _ = handle.update(cx, |_, window, cx| {
            save_window_position(shared, window, cx);
        });
    } else {
        let _ = shared.read(cx).save();
    }
    crate::platform::remove_tray_icon();
    cx.quit();
}

fn main() {
    let cli = CliOptions::from_env_and_args();
    application().with_assets(Assets).run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(embedded_fonts());
        // gpui-kit base Input 需要先 init（theme/focus 基礎設施）。
        gpui_kit::init(cx);

        let shared = cx.new(|_| SharedState::new(&cli));
        // HTC_HOME_CLOCK_STYLE 覆寫啟動樣式（驗證用，不寫回設定檔）。
        if let Some(style) = styles::style_from_env() {
            shared.update(cx, |state, _| state.apply_style_override(style));
        }
        menu::register_app_menu_actions(&shared, cx);
        open_main_window(&shared, cx);

        let settings = shared.read(cx).settings.clone();
        sync_status_item(settings.common.use_tray_icon && !cli.no_icon);
        sync_dock_icon(&settings, cli.no_icon);

        if let Some(kind) = cli.demo {
            shared.update(cx, |state, cx| {
                state.request_demo(kind);
                cx.notify();
            });
        }
        if cli.open_options {
            open_options_window(&shared, cx);
        }
        // 驗證用：HTCHOME_POP_MENU=1 啟動 2 秒後彈出右鍵選單
        // （重現/驗證選單追蹤期間 timer 重入 crash 的修正）。
        if std::env::var_os("HTCHOME_POP_MENU").is_some() {
            let shared_for_menu = shared.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                cx.update(|cx| {
                    let (settings, handle) = {
                        let state = shared_for_menu.read(cx);
                        (state.settings.clone(), state.main_window)
                    };
                    if let Some(handle) = handle {
                        let _ = handle.update(cx, |_, window, _| {
                            crate::platform::pop_up_context_menu(
                                window,
                                &settings,
                                gpui::point(px(250.0), px(100.0)),
                            );
                        });
                    }
                });
            })
            .detach();
        }

        // 驗證用：HTCHOME_CAPTURE_PNG=<path> 啟動數秒後以
        // GPUI render_to_image 輸出主視窗實際畫面 PNG（拍攝
        // 樣式預覽圖/版面驗證；SSH 無螢幕截圖權限時使用）；
        // HTCHOME_CAPTURE_OPTIONS_PNG 同理輸出設定視窗。
        for (env_name, is_options) in [
            ("HTCHOME_CAPTURE_PNG", false),
            ("HTCHOME_CAPTURE_OPTIONS_PNG", true),
        ] {
            if let Ok(capture_path) = std::env::var(env_name) {
                let shared_for_capture = shared.clone();
                let delay = std::env::var("HTCHOME_CAPTURE_DELAY_SECS")
                    .ok()
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(6);
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(delay))
                        .await;
                    cx.update(|cx| {
                        let state = shared_for_capture.read(cx);
                        let handle = if is_options {
                            state.options_window
                        } else {
                            state.main_window
                        };
                        if let Some(handle) = handle {
                            let _ = handle.update(cx, |_, window, _| {
                                if let Ok(image) = window.render_to_image() {
                                    let _ = image.save(&capture_path);
                                }
                            });
                        }
                    });
                })
                .detach();
            }
        }

        // 驗證用：HTCHOME_TEST_SCALE=<percent>:<delay_secs>[:<resize_delay_secs>]
        // 啟動數秒後比照 Options 套用路徑切換 Widget Size
        // （更新 SharedState + notify，再 resize 主視窗），
        // 驗證 scale 切換當下視窗/底版幾何是否同步更新；
        // resize_delay_secs > 0 時延遲 resize，強制 render
        // 先於視窗 resize（macOS 非同步 resize 競態重現）；
        // 不寫回設定檔（隔離 -c 設定下使用）。
        if let Ok(spec) = std::env::var("HTCHOME_TEST_SCALE") {
            let mut parts = spec.split(':');
            let percent = parts.next().and_then(|v| v.parse::<f64>().ok());
            let delay = parts
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(3);
            let resize_delay = parts
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            if let Some(percent) = percent {
                let shared_for_scale = shared.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_secs(delay))
                        .await;
                    let (settings, handle) = cx.update(|cx| {
                        shared_for_scale.update(cx, |state, cx| {
                            state.settings.common.scale = percent / 100.0;
                            state.request_refresh();
                            cx.notify();
                            (state.settings.clone(), state.main_window)
                        })
                    });
                    if resize_delay > 0 {
                        cx.background_executor()
                            .timer(Duration::from_secs(resize_delay))
                            .await;
                    }
                    cx.update(|cx| {
                        if let Some(handle) = handle {
                            let _ = handle.update(cx, |_, window, _| {
                                window.resize(style_window_size(&settings));
                                apply_main_window_behavior(window, &settings, false);
                            });
                        }
                    });
                })
                .detach();
            }
        }

        // 原生選單（右鍵選單 / status item）命令佇列輪詢。
        let shared_for_poll = shared.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                // 選單追蹤（巢狀 run loop）期間不執行命令，避免在選單
                // 尚未關閉時更新 entity/視窗造成重入；命令留在佇列，
                // 選單關閉後下一輪 poll 再執行。
                if crate::platform::menu_is_tracking() {
                    continue;
                }
                let context_commands = drain_context_commands();
                let tray_commands = drain_tray_commands();
                if context_commands.is_empty() && tray_commands.is_empty() {
                    continue;
                }
                let shared = shared_for_poll.clone();
                cx.update(|cx| {
                    for command in context_commands {
                        execute_context_command(command, &shared, cx);
                    }
                    for command in tray_commands {
                        match command {
                            TrayCommand::Close => quit_app(&shared, cx),
                            TrayCommand::LaunchWidget(path) => {
                                if let Err(error) = launch_widget(&path) {
                                    crate::platform::report_error(&format!(
                                        "啟動 widget 失敗 {}：{error}",
                                        path.display()
                                    ));
                                }
                            }
                        }
                    }
                });
            }
        })
        .detach();

        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn flip_info_and_forecast_within_base() {
        // 右欄：溫度盒底距底版底（weather_area 座標59）
        // 至少8、高低溫盒底不超出溫度盒底、附加列完整
        // 在底版內、預報內容不超出預報列高。
        let temp_top = FLIP_RIGHT_TOP + FLIP_DATE_LINE_H + FLIP_DATE_MB + FLIP_TEMP_MT;
        let temp_bottom = temp_top + FLIP_TEMP_LINE_H;
        assert!(temp_bottom <= FLIP_BASE_BOTTOM - 8.0);
        let hl_bottom = temp_top + FLIP_HL_MT + FLIP_HL_LINE_H * 2.0;
        assert!(hl_bottom <= temp_bottom);
        assert!(FLIP_DETAIL_TOP + FLIP_DETAIL_H <= FLIP_BASE_BOTTOM);
        assert!(FLIP_FORECAST_CONTENT_H <= FLIP_FORECAST_H);
    }
}
