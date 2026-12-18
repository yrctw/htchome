//! 天氣模型，對應原版 `Weather.Base`。

use serde::{Deserialize, Serialize};

/// 溫度單位。原版 `TemperatureScale`：Fahrenheit=0、Celsius=1（另有 Null=-1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TemperatureScale {
    Fahrenheit,
    #[default]
    Celsius,
}

/// 風速單位。原版 `WindSpeedScale`：Mph=0、Kmh=1、Ms=2。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WindSpeedScale {
    Mph,
    #[default]
    Kmh,
    Ms,
}

impl WindSpeedScale {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mph => "mph",
            Self::Kmh => "km/h",
            Self::Ms => "m/s",
        }
    }
}

/// 天氣狀態（動畫/音效分類）。原版 `WeatherState`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherState {
    None,
    Clear,
    SmallRain,
    HeavyRain,
    Snow,
    Storm,
    Fog,
    Clouds,
    Wind,
    PartlyCloud,
    PartlySunny,
}

/// 地點。原版 `LocationData`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LocationData {
    pub city: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
    /// 供應商專屬地點代碼（OpenMeteo 為 "lat,lon,city"）。
    pub code: String,
    /// 搜尋結果列表顯示用的目前溫度/圖示（原版搜尋時批次填入）。
    pub temperature: Option<i32>,
    pub sky_code: Option<i32>,
}

/// 單日預報。原版 `ForecastData`；`sky_code` 為天氣圖編號
/// （`assets/weather/weather_{sky_code}.png`），0 表示無圖示。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastData {
    pub high_temperature: i32,
    pub low_temperature: i32,
    pub text: String,
    pub sky_code: i32,
    pub url: Option<String>,
}

impl Default for ForecastData {
    fn default() -> Self {
        Self {
            high_temperature: 0,
            low_temperature: 0,
            text: String::new(),
            sky_code: 1,
            url: None,
        }
    }
}

/// 完整天氣報告。原版 `WeatherData`（含原版拼字 `Curent`，Rust 版正名為 `current`）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WeatherData {
    pub location: LocationData,
    pub temperature: i32,
    pub feels_like: i32,
    pub wind_speed: i32,
    pub humidity: i32,
    pub current: ForecastData,
    pub forecast_list: Vec<ForecastData>,
}

/// 天氣圖編號 → 動畫狀態，對應原版 `WeatherConverter.ConvertSkyCodeToWeatherState`
/// 的分類用途（動畫本身尚未實作，見 PARITY.md）。
pub fn sky_code_to_state(sky_code: i32) -> WeatherState {
    match sky_code {
        1 | 33 => WeatherState::Clear,
        2 | 3 | 34 | 35 => WeatherState::PartlySunny,
        4 | 5 | 6 | 36 => WeatherState::PartlyCloud,
        7 | 8 | 38 => WeatherState::Clouds,
        11 | 37 => WeatherState::Fog,
        12 | 13 | 39 | 40 => WeatherState::SmallRain,
        18 | 25 | 26 | 41 | 42 => WeatherState::HeavyRain,
        15 | 16 | 17 | 43 | 44 => WeatherState::Storm,
        19..=24 | 29..=32 | 45..=54 => WeatherState::Snow,
        _ => WeatherState::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_code_states() {
        assert_eq!(sky_code_to_state(1), WeatherState::Clear);
        assert_eq!(sky_code_to_state(33), WeatherState::Clear);
        assert_eq!(sky_code_to_state(15), WeatherState::Storm);
        assert_eq!(sky_code_to_state(0), WeatherState::None);
    }

    #[test]
    fn forecast_default_sky_code_is_one() {
        // 原版 ForecastData 建構子預設 SkyCode = 1。
        assert_eq!(ForecastData::default().sky_code, 1);
    }
}
