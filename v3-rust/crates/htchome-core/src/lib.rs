//! HTC Home（v3）Rust 重寫的共用核心。
//!
//! 對應原版 `Home.Base` + `Weather.Base` + `Extensions/Weather/*`：
//! - [`settings`]：各 widget 設定（原版 `Widgets/*/Settings.cs`，XML 持久化；
//!   Rust 版改 JSON 存於 `~/Library/Application Support/HTC Home/`，欄位與預設值對齊原版）
//! - [`weather`]：天氣模型（原版 `WeatherData`/`ForecastData`/`LocationData` 與各 scale/state enum）
//! - [`providers`]：天氣供應商介面（原版 `IWeatherProvider`）與 OpenMeteo 實作；
//!   MSN / Wttr 已移植原版 Extensions/Weather 的請求與解析（見 PARITY.md）。

pub mod providers;
pub mod settings;
pub mod weather;
