//! Widget 設定，對應原版 `Widgets/*/Settings.cs`。
//!
//! 原版以 XML 序列化存檔（`Home.Base/XmlSerializable.cs`）；Rust 版改存 JSON
//! 於 `~/Library/Application Support/HTC Home/<widget>.json`（macOS 慣例位置）。
//! 欄位與預設值盡量對齊原版，差異在 PARITY.md 標記：
//! - 原版 Clock/Weather 預設供應商為 MSN 且無預設地點（首次啟動顯示 SetupLocation）；
//!   本階段 MSN 尚未實作，預設改 OpenMeteo + 臺北，讓垂直切片開箱能顯示真實天氣。
//! - Windows 專屬欄位（UseAero、UseTrayIcon、DisableUnminimizer、Proxy 密碼等）
//!   保留欄位以利對照，macOS 對應行為尚未實作。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::weather::{TemperatureScale, WindSpeedScale};

/// 設定檔路徑：macOS `~/Library/Application Support/HTC Home/<name>.json`；
/// Windows `%APPDATA%\HTC Home\<name>.json`。
pub fn settings_path(name: &str) -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("HTC Home");
    #[cfg(not(target_os = "windows"))]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Library/Application Support/HTC Home");
    base.join(format!("{name}.json"))
}

/// 讀取 JSON 設定；檔案不存在或解析失敗時回傳預設值（原版行為相同方向：載入失敗用預設）。
pub fn load<T: Default + for<'de> Deserialize<'de>>(name: &str) -> T {
    let path = settings_path(name);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => T::default(),
    }
}

/// 寫入 JSON 設定（建立目錄、原子寫入：先寫暫存檔再 rename）。
pub fn save<T: Serialize>(name: &str, value: &T) -> std::io::Result<()> {
    let path = settings_path(name);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

/// Widget size（Scale）範圍：原版滑桿 20%–100%（0.2–1.0）；應使用者
/// 要求（高解析度螢幕普及）上限放大為原版最大值的兩倍 200%（2.0），
/// 下限與預設值（100%）不變。四個 widget 共用此定義。
pub const SCALE_MIN: f64 = 0.2;
pub const SCALE_MAX: f64 = 2.0;

/// 將 Scale 設定夾在允許範圍內（既有設定值不重置，僅超出上限者夾回）。
pub fn clamp_scale(scale: f64) -> f64 {
    scale.clamp(SCALE_MIN, SCALE_MAX)
}

/// HyperGlass 效果濃度範圍：0.0（無 tint、原效果）..=
/// 1.0（最濃，深藍灰 tint alpha 0.75）。設定滑桿以
/// 百分比 0%..=100% 呈現，預設 0% 維持既有效果，
/// 使用者可調高底版濃度提高白字可視度。
pub const HYPER_GLASS_OPACITY_MIN: f64 = 0.0;
pub const HYPER_GLASS_OPACITY_MAX: f64 = 1.0;

pub fn clamp_hyper_glass_opacity(value: f64) -> f64 {
    if value.is_nan() {
        HYPER_GLASS_OPACITY_MIN
    } else {
        value.clamp(HYPER_GLASS_OPACITY_MIN, HYPER_GLASS_OPACITY_MAX)
    }
}

/// 位置顯示名稱：使用者在設定→天氣填了「覆寫位置名稱」時以其取代
/// 從位置欄位選取的地區名稱（僅顯示，天氣資料仍以選取位置抓取）；
/// 留空或只有空白時顯示選取地區名稱。覆寫名稱前後空白會去除。
pub fn display_location_name(override_name: &str, city: &str) -> String {
    let trimmed = override_name.trim();
    if trimmed.is_empty() {
        city.to_string()
    } else {
        trimmed.to_string()
    }
}

/// 四個 widget 共通欄位（原版各 Settings.cs 重複定義的部份）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CommonSettings {
    pub autostart: bool,
    pub language: String,
    pub top_most: bool,
    pub left: f64,
    pub top: f64,
    pub scale: f64,
    pub opacity: f64,
    pub pin: bool,
    pub use_tray_icon: bool,
    pub use_software_rendering: bool,
    pub disable_unminimizer: bool,
    pub check_for_updates: bool,
    pub silent_update: bool,
    pub update_interval: f64,
    pub options_width: f64,
    pub options_height: f64,
    /// 自訂字型 family name（設定→一般→外觀「字型」下拉選單）；
    /// 空字串 = 「預設」，依語言 fallback 鏈（見 htchome-ui
    /// default_font）。非原版欄位；舊設定檔缺此欄位時以空字串
    /// 補齊（serde default），相容。
    pub font_family: String,
}

impl Default for CommonSettings {
    fn default() -> Self {
        Self {
            autostart: false,
            language: "zh-TW".into(),
            top_most: false,
            left: -100.0,
            top: -100.0,
            scale: 1.0,
            opacity: 1.0,
            pin: false,
            use_tray_icon: false,
            use_software_rendering: false,
            disable_unminimizer: false,
            check_for_updates: false,
            silent_update: false,
            update_interval: 60.0,
            options_width: 520.0,
            options_height: 480.0,
            font_family: String::new(),
        }
    }
}

/// Clock 樣式。原版 `Clock.Styles`（數值順序相同）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ClockStyle {
    #[default]
    FlipClock,
    AnalogClockBig,
    AnalogClockSmall,
    DualClock,
    ModernFlipClock,
    WideFlipClock,
    FlipClockNoWeather,
    Sense4FlipClock,
    /// 新增樣式（原版無）：Sense4FlipClock 的寬版，版面關係如
    /// FlipClock -> WideFlipClock。序列化為名稱，舊設定檔相容。
    Sense4WideFlipClock,
    /// 新增樣式（原版無）：Sense4FlipClock 版面不變，底版與
    /// 翻頁葉片套用 Liquid Glass 材質（GPUI 無 backdrop blur，
    /// 以半透明漸層/邊緣高光/光澤帶近似，見 PARITY.md）。
    /// 尾端追加，序列化為名稱，舊設定檔相容。
    /// 2026-12-19 更名（原 LiquidGlassFlipClock），alias 讀舊檔。
    #[serde(alias = "LiquidGlassFlipClock")]
    GlassFlipClock,
    /// 新增樣式（原版無）：Sense4WideFlipClock 版面不變，
    /// 底版與翻頁葉片套用 Liquid Glass 材質。
    /// 2026-12-19 更名（原 LiquidGlassWideFlipClock），alias 讀舊檔。
    #[serde(alias = "LiquidGlassWideFlipClock")]
    GlassWideFlipClock,
    /// 新增樣式（2026-12-19）：GlassFlipClock 版面，底版改
    /// 平台真玻璃（macOS 26+ NSGlassEffectView；Windows
    /// HyperGlass 待接線），不可用時 fallback 自繪 Glass。
    HyperGlassFlipClock,
    /// 新增樣式（2026-12-19）：GlassWideFlipClock 的真玻璃版。
    HyperGlassWideFlipClock,
}

/// Clock 設定（原版 `Widgets/Clock/Settings.cs`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockSettings {
    #[serde(flatten)]
    pub common: CommonSettings,
    pub style: ClockStyle,
    pub use_aero: bool,
    pub date_format: String,
    pub location_code: Option<String>,
    /// 覆寫位置名稱（使用者新增功能，原版無此欄位）：非空時資訊列
    /// 地點顯示改用此名稱，天氣資料仍以 location_code 抓取；
    /// 留空顯示選取地區名稱。舊設定檔無此欄位時預設空字串。
    pub location_name_override: String,
    pub show_weather: bool,
    pub show_weather_animation: bool,
    pub show_forecast: bool,
    pub show_high_low: bool,
    pub show_feels_like: bool,
    pub show_wind_speed: bool,
    pub show_humidity: bool,
    pub use_custom_time: bool,
    pub first_time_zone_id: String,
    pub second_time_zone_id: String,
    pub first_clock_name: String,
    pub second_clock_name: String,
    /// 0 = 12 小時制，1 = 24 小時制（原版註解）。
    pub time_format: i32,
    /// 天氣更新間隔（分鐘），原版預設 20。
    pub refresh_interval: f64,
    pub temp_scale: TemperatureScale,
    pub wind_speed_scale: WindSpeedScale,
    pub provider: String,
    pub show_clock_name: bool,
    pub clock_name: String,
    pub last_hour: i32,
    pub last_minute: i32,
    pub last_second: i32,
    pub disable_shadows: bool,
    pub enable_sounds: bool,
    pub use_proxy: bool,
    pub proxy_address: Option<String>,
    pub proxy_port: i32,
    pub proxy_username: Option<String>,
    /// HyperGlass 效果濃度（設定滑桿 0%..=100%，存
    /// 0.0..=1.0）：底版深藍灰 tint 濃度，調高提高
    /// 白字可視度；預設 0.0 = 無 tint、維持原效果。
    /// 僅 HyperGlass/HyperGlassWide 底版使用，不影響
    /// 整體視窗 opacity 與其他樣式。非原版欄位；舊
    /// 設定檔缺此欄位時以 0.0 補齊（serde default）。
    pub hyper_glass_opacity: f64,
}

impl Default for ClockSettings {
    fn default() -> Self {
        Self {
            common: CommonSettings::default(),
            style: ClockStyle::FlipClock,
            use_aero: false,
            date_format: "ddd, d MMMM".into(),
            // 與原版差異：原版無預設地點、供應商 MSN；本階段 MSN 未實作，
            // 預設 OpenMeteo + 臺北（見 PARITY.md）。
            location_code: Some("25.033,121.5654,臺北".into()),
            location_name_override: String::new(),
            show_weather: true,
            show_weather_animation: true,
            show_forecast: false,
            show_high_low: true,
            show_feels_like: false,
            show_wind_speed: false,
            show_humidity: false,
            use_custom_time: false,
            first_time_zone_id: "Asia/Taipei".into(),
            second_time_zone_id: "UTC".into(),
            first_clock_name: "Clock".into(),
            second_clock_name: "UTC".into(),
            time_format: 1,
            refresh_interval: 20.0,
            temp_scale: TemperatureScale::Celsius,
            wind_speed_scale: WindSpeedScale::Kmh,
            provider: "OpenMeteo".into(),
            show_clock_name: true,
            clock_name: "Clock".into(),
            last_hour: 0,
            last_minute: 0,
            last_second: 0,
            disable_shadows: false,
            enable_sounds: true,
            use_proxy: false,
            proxy_address: None,
            proxy_port: 0,
            proxy_username: None,
            hyper_glass_opacity: 0.0,
        }
    }
}

/// Weather 樣式。原版 `Weather.Styles`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WeatherStyle {
    #[default]
    Large,
    Medium,
    Small,
    Metro,
}

/// Weather 設定（原版 `Widgets/Weather/Settings.cs`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherSettings {
    #[serde(flatten)]
    pub common: CommonSettings,
    pub style: WeatherStyle,
    pub use_aero: bool,
    pub location_code: Option<String>,
    /// 覆寫位置名稱（同 ClockSettings，僅顯示用，預設空字串）。
    pub location_name_override: String,
    pub show_feels_like: bool,
    /// 顯示濕度/風速（原版 ShowHW）。
    pub show_hw: bool,
    pub refresh_interval: f64,
    pub temp_scale: TemperatureScale,
    pub wind_speed_scale: WindSpeedScale,
    pub provider: String,
    pub enable_sounds: bool,
    pub enable_overlay_icon: bool,
    pub use_proxy: bool,
}

impl Default for WeatherSettings {
    fn default() -> Self {
        Self {
            common: CommonSettings {
                disable_unminimizer: true,
                ..CommonSettings::default()
            },
            style: WeatherStyle::Large,
            use_aero: false,
            location_code: Some("25.033,121.5654,臺北".into()),
            location_name_override: String::new(),
            show_feels_like: false,
            show_hw: false,
            refresh_interval: 20.0,
            temp_scale: TemperatureScale::Celsius,
            wind_speed_scale: WindSpeedScale::Kmh,
            provider: "OpenMeteo".into(),
            enable_sounds: true,
            enable_overlay_icon: false,
            use_proxy: false,
        }
    }
}

/// News 樣式。原版 `News.Styles`（Small 無對應視窗，原版 App 只開 Classic/Modern/Wide）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NewsStyle {
    #[default]
    Classic,
    Modern,
    Small,
    Wide,
}

/// News 設定（原版 `Widgets/News/Settings.cs`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NewsSettings {
    #[serde(flatten)]
    pub common: CommonSettings,
    pub use_aero: bool,
    pub debug: bool,
    pub feeds: Vec<String>,
    pub max_items: i32,
    pub show_preview_in_browser: bool,
    pub style: NewsStyle,
    /// 新聞輪播間隔（秒），原版預設 30。
    pub news_interval: i32,
    pub compact_mode: bool,
}

impl Default for NewsSettings {
    fn default() -> Self {
        Self {
            common: CommonSettings {
                disable_unminimizer: true,
                ..CommonSettings::default()
            },
            use_aero: false,
            debug: false,
            // 原版 App.xaml.cs 首次啟動加入的預設 feed。
            feeds: vec!["https://github.com/artemshuba/htchome/releases.atom".into()],
            max_items: 50,
            show_preview_in_browser: false,
            style: NewsStyle::Classic,
            news_interval: 30,
            compact_mode: false,
        }
    }
}

/// Photos 設定（原版 `Widgets/Photos/Settings.cs`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PhotosSettings {
    #[serde(flatten)]
    pub common: CommonSettings,
    pub debug: bool,
    pub max_size: f64,
    pub pics_folder: String,
    pub switch_random: bool,
    pub switch_automatically: bool,
    /// 切換間隔（分鐘），原版預設 5。
    pub switch_interval: f64,
    pub angle: f64,
}

impl Default for PhotosSettings {
    fn default() -> Self {
        Self {
            common: CommonSettings {
                disable_unminimizer: true,
                scale: 0.6,
                ..CommonSettings::default()
            },
            debug: false,
            max_size: 500.0,
            // 原版預設為 Windows 桌布資料夾；macOS 改 ~/Pictures（見 PARITY.md）。
            pics_folder: "~/Pictures".into(),
            switch_random: true,
            switch_automatically: true,
            switch_interval: 5.0,
            angle: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_defaults_match_original() {
        let s = ClockSettings::default();
        assert_eq!(s.style, ClockStyle::FlipClock);
        assert!(s.show_weather);
        assert!(s.show_weather_animation);
        assert!(!s.show_forecast);
        assert!(s.show_high_low);
        assert_eq!(s.refresh_interval, 20.0);
        assert_eq!(s.temp_scale, TemperatureScale::Celsius);
        assert_eq!(s.wind_speed_scale, WindSpeedScale::Kmh);
        assert_eq!(s.date_format, "ddd, d MMMM");
        assert_eq!(s.time_format, 1);
        assert_eq!(s.common.scale, 1.0);
        assert_eq!(s.common.opacity, 1.0);
        assert_eq!(s.common.options_width, 520.0);
        assert_eq!(s.common.options_height, 480.0);
    }

    #[test]
    fn settings_json_round_trip_and_partial() {
        let s = ClockSettings::default();
        let text = serde_json::to_string(&s).unwrap();
        let back: ClockSettings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.provider, s.provider);
        // 缺欄位的舊設定檔應以預設值補齊（serde default）。
        let partial: ClockSettings = serde_json::from_str(r#"{"show_forecast":true}"#).unwrap();
        assert!(partial.show_forecast);
        assert!(partial.show_weather);
    }

    #[test]
    fn location_name_override_display_logic() {
        // 非空覆寫取代地區名稱（前後空白去除）。
        assert_eq!(display_location_name("家裡", "新竹"), "家裡");
        assert_eq!(display_location_name("  Home  ", "Hsinchu"), "Home");
        // 留空或只有空白時顯示選取地區名稱。
        assert_eq!(display_location_name("", "新竹"), "新竹");
        assert_eq!(display_location_name("   ", "新竹"), "新竹");
        assert_eq!(display_location_name("", ""), "");
    }

    #[test]
    fn location_name_override_old_settings_compat() {
        // 舊設定檔無此欄位：預設空字串，其餘欄位不受影響。
        let old: ClockSettings =
            serde_json::from_str(r#"{"location_code":"22.4621,120.4733,新竹"}"#).unwrap();
        assert_eq!(old.location_name_override, "");
        assert_eq!(old.location_code.as_deref(), Some("22.4621,120.4733,新竹"));
        // 新欄位可存讀。
        let s = ClockSettings {
            location_name_override: "家裡".into(),
            ..ClockSettings::default()
        };
        let back: ClockSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.location_name_override, "家裡");
        let w: WeatherSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(w.location_name_override, "");
    }

    #[test]
    fn font_family_old_settings_compat() {
        // 舊設定檔無 font_family：預設空字串（= 選單「預設」，
        // 依語言 fallback 鏈）。
        let old: ClockSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.common.font_family, "");
        assert_eq!(ClockSettings::default().common.font_family, "");
        // 自訂字型可存讀。
        let mut s = ClockSettings::default();
        s.common.font_family = "Arial".into();
        let back: ClockSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.common.font_family, "Arial");
    }

    #[test]
    fn hyper_glass_opacity_old_settings_compat() {
        // 舊設定檔無 hyper_glass_opacity：預設 0.0
        // （無 tint、維持原 HyperGlass 效果）。
        let old: ClockSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.hyper_glass_opacity, 0.0);
        assert_eq!(ClockSettings::default().hyper_glass_opacity, 0.0);
        // 新欄位可存讀，範圍夾在 0.0..=1.0。
        let s = ClockSettings {
            hyper_glass_opacity: 0.6,
            ..ClockSettings::default()
        };
        let back: ClockSettings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.hyper_glass_opacity, 0.6);
        assert_eq!(clamp_hyper_glass_opacity(-0.5), 0.0);
        assert_eq!(clamp_hyper_glass_opacity(1.5), 1.0);
        assert_eq!(clamp_hyper_glass_opacity(f64::NAN), 0.0);
    }

    #[test]
    fn photos_defaults_match_original() {
        let s = PhotosSettings::default();
        assert_eq!(s.common.scale, 0.6);
        assert_eq!(s.max_size, 500.0);
        assert!(s.switch_random);
        assert_eq!(s.switch_interval, 5.0);
    }

    #[test]
    fn glass_style_renamed_alias_reads_old_names() {
        // 2026-12-19 更名 LiquidGlass* -> Glass*：舊設定檔
        // 序列化名稱以 serde alias 對應，新存檔寫 Glass*。
        let old: ClockStyle = serde_json::from_str(r#""LiquidGlassFlipClock""#).unwrap();
        assert_eq!(old, ClockStyle::GlassFlipClock);
        let old_wide: ClockStyle = serde_json::from_str(r#""LiquidGlassWideFlipClock""#).unwrap();
        assert_eq!(old_wide, ClockStyle::GlassWideFlipClock);
        assert_eq!(
            serde_json::to_string(&ClockStyle::GlassFlipClock).unwrap(),
            r#""GlassFlipClock""#
        );
        assert_eq!(
            serde_json::to_string(&ClockStyle::GlassWideFlipClock).unwrap(),
            r#""GlassWideFlipClock""#
        );
    }
}
