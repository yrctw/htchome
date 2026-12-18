//! 天氣供應商，對應原版 `Weather.Base/IWeatherProvider.cs` 與
//! `Extensions/Weather/{MSN,OpenMeteo,Wttr}`。
//!
//! OpenMeteo（移植 `OpenMeteoCore.cs` 的 URL、location code 格式、
//! JSON 解析、WMO code 對照與 caption；caption 另補 zh-TW）、
//! MSN（移植 `Extensions/Weather/MSN` 的 find.aspx XML 搜尋與
//! service.weather.microsoft.com current/forecast JSON）與
//! Wttr（移植 `Extensions/Weather/Wttr` 的 wttr.in j1）皆已實作。
//! 原版怪癖多刻意保留並在各處註解說明。

use crate::weather::{ForecastData, LocationData, TemperatureScale, WeatherData, WindSpeedScale};

#[derive(Debug)]
pub enum ProviderError {
    NotImplemented(&'static str),
    InvalidLocationCode(String),
    Http(String),
    Parse(String),
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotImplemented(name) => write!(f, "供應商 {name} 尚未實作"),
            Self::InvalidLocationCode(code) => write!(f, "無法解析地點代碼：{code}"),
            Self::Http(msg) => write!(f, "網路請求失敗：{msg}"),
            Self::Parse(msg) => write!(f, "回應解析失敗：{msg}"),
        }
    }
}

impl std::error::Error for ProviderError {}

pub type ProviderResult<T> = Result<T, ProviderError>;

/// 天氣供應商介面。原版 `IWeatherProvider`：
/// `GetLocations(query, culture)` 與
/// `GetWeatherReport(culture, location, tempScale, windSpeedScale, baseUtcOffset)`。
/// `base_utc_offset_minutes` 供非系統時區時決定日/夜圖示（OpenMeteo 用 is_day，不需要）。
pub trait WeatherProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn get_locations(&self, query: &str, language: &str) -> ProviderResult<Vec<LocationData>>;
    fn get_weather_report(
        &self,
        language: &str,
        location: &LocationData,
        temp_scale: TemperatureScale,
        wind_speed_scale: WindSpeedScale,
        base_utc_offset_minutes: i32,
    ) -> ProviderResult<WeatherData>;
}

/// 依名稱取得供應商（原版由 ExtrasManager 載入擴充組件；Rust 版先靜態對照）。
pub fn provider_by_name(name: &str) -> Box<dyn WeatherProvider> {
    match name {
        "MSN" => Box::new(MsnProvider),
        "Wttr" | "wttr.in" => Box::new(WttrProvider),
        _ => Box::new(OpenMeteoProvider),
    }
}

fn http_get(url: &str) -> ProviderResult<String> {
    let mut response = ureq::get(url)
        .header("User-Agent", "HTC Home (Rust rewrite)")
        .call()
        .map_err(|e| ProviderError::Http(e.to_string()))?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|e| ProviderError::Http(e.to_string()))
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// OpenMeteo 供應商（移植 `Extensions/Weather/OpenMeteo`）。
pub struct OpenMeteoProvider;

impl OpenMeteoProvider {
    // https://open-meteo.com/en/docs — 非商業免費、免 API key（原版註解）。
    pub const GEOCODING_URL: &'static str = "https://geocoding-api.open-meteo.com/v1/search?name={query}&count=8&language={lang}&format=json";
    pub const FORECAST_URL: &'static str = "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=6&timezone=auto&temperature_unit={temp_unit}&wind_speed_unit={wind_unit}";
    pub const SEARCH_RESULTS_WEATHER_URL: &'static str = "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,weather_code,is_day&temperature_unit={temp_unit}";

    /// 座標格式化：原版 `ToString("0.####")`（最多 4 位小數）。
    pub fn format_coordinate(value: f64) -> String {
        let s = format!("{value:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }

    /// Location code 格式 "lat,lon,city"（原版 `MakeLocationCode`）。
    pub fn make_location_code(lat: f64, lon: f64, city: &str) -> String {
        let mut code = format!(
            "{},{}",
            Self::format_coordinate(lat),
            Self::format_coordinate(lon)
        );
        if !city.is_empty() {
            code.push(',');
            code.push_str(city);
        }
        code
    }

    /// 解析 location code（原版 `TryParseLocationCode`；城市名可含逗號）。
    pub fn parse_location_code(code: &str) -> Option<(f64, f64, Option<String>)> {
        let mut parts = code.splitn(3, ',');
        let lat: f64 = parts.next()?.trim().parse().ok()?;
        let lon: f64 = parts.next()?.trim().parse().ok()?;
        let city = parts.next().map(|s| s.to_string());
        Some((lat, lon, city))
    }

    /// 解析 geocoding 回應（原版 `ParseGeocodingResults`）。
    pub fn parse_geocoding_results(json: &str) -> ProviderResult<Vec<LocationData>> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let mut result = Vec::new();
        if let Some(results) = value.get("results").and_then(|v| v.as_array()) {
            for el in results {
                let city = el
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let country = el
                    .get("country")
                    .and_then(|v| v.as_str())
                    .or_else(|| el.get("admin1").and_then(|v| v.as_str()))
                    .unwrap_or_default()
                    .to_string();
                let lat = el
                    .get("latitude")
                    .and_then(|v| v.as_f64())
                    .unwrap_or_default();
                let lon = el
                    .get("longitude")
                    .and_then(|v| v.as_f64())
                    .unwrap_or_default();
                result.push(LocationData {
                    code: Self::make_location_code(lat, lon, &city),
                    city,
                    country,
                    lat,
                    lon,
                    temperature: None,
                    sky_code: None,
                });
            }
        }
        Ok(result)
    }

    /// 解析 forecast 回應（原版 `ParseForecast`）。
    pub fn parse_forecast(json: &str, language: &str) -> ProviderResult<WeatherData> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let current = value
            .get("current")
            .ok_or_else(|| ProviderError::Parse("缺少 current".into()))?;
        let get_i32 = |v: &serde_json::Value, key: &str| -> i32 {
            v.get(key)
                .and_then(|x| x.as_f64())
                .map(|x| x.round() as i32)
                .unwrap_or_default()
        };
        let current_code = get_i32(current, "weather_code");
        let is_day = get_i32(current, "is_day") == 1;
        let mut report = WeatherData {
            temperature: get_i32(current, "temperature_2m"),
            feels_like: get_i32(current, "apparent_temperature"),
            humidity: get_i32(current, "relative_humidity_2m"),
            wind_speed: get_i32(current, "wind_speed_10m"),
            current: ForecastData {
                text: Self::caption(current_code, language).to_string(),
                sky_code: Self::weather_pic(current_code, is_day),
                ..ForecastData::default()
            },
            ..WeatherData::default()
        };
        if let Some(daily) = value.get("daily") {
            let codes = daily.get("weather_code").and_then(|v| v.as_array());
            let highs = daily.get("temperature_2m_max").and_then(|v| v.as_array());
            let lows = daily.get("temperature_2m_min").and_then(|v| v.as_array());
            if let (Some(codes), Some(highs), Some(lows)) = (codes, highs, lows) {
                for (i, code) in codes.iter().enumerate().take(6) {
                    let day_code = code.as_f64().map(|x| x.round() as i32).unwrap_or_default();
                    report.forecast_list.push(ForecastData {
                        high_temperature: highs
                            .get(i)
                            .and_then(|v| v.as_f64())
                            .map(|x| x.round() as i32)
                            .unwrap_or_default(),
                        low_temperature: lows
                            .get(i)
                            .and_then(|v| v.as_f64())
                            .map(|x| x.round() as i32)
                            .unwrap_or_default(),
                        sky_code: Self::weather_pic(day_code, true),
                        text: Self::caption(day_code, language).to_string(),
                        url: None,
                    });
                }
            }
        }
        Ok(report)
    }

    /// WMO 天氣碼 → 內部天氣圖編號（原版 `GetWeatherPic`，逐項對照移植）。
    pub fn weather_pic(wmo_code: i32, is_day: bool) -> i32 {
        match wmo_code {
            0 => {
                if is_day {
                    1
                } else {
                    33
                }
            }
            1 => {
                if is_day {
                    2
                } else {
                    34
                }
            }
            2 => {
                if is_day {
                    4
                } else {
                    36
                }
            }
            3 => 8,
            45 | 48 => {
                if is_day {
                    11
                } else {
                    37
                }
            }
            51 | 53 | 55 | 56 | 57 | 61 | 63 => 12,
            80 | 81 => {
                if is_day {
                    13
                } else {
                    40
                }
            }
            65 | 66 | 67 | 82 => 18,
            71 | 73 | 77 | 85 => 22,
            75 | 86 => 24,
            95 | 96 | 99 => 15,
            _ => {
                if is_day {
                    1
                } else {
                    33
                }
            }
        }
    }

    /// 天氣狀況文字（原版 `GetCaption` 只有 en/ru；Rust 版另補 zh-TW）。
    pub fn caption(wmo_code: i32, language: &str) -> &'static str {
        let lang = language.to_ascii_lowercase();
        let (zh, ru, en) = match wmo_code {
            0 => ("晴", "Ясно", "Clear"),
            1 => ("大致晴朗", "Преимущественно ясно", "Mainly clear"),
            2 => ("多雲時晴", "Переменная облачность", "Partly cloudy"),
            3 => ("陰", "Пасмурно", "Overcast"),
            45 | 48 => ("霧", "Туман", "Fog"),
            51 | 53 | 55 => ("毛毛雨", "Морось", "Drizzle"),
            56 | 57 => ("凍毛毛雨", "Ледяная морось", "Freezing drizzle"),
            61 => ("小雨", "Небольшой дождь", "Light rain"),
            63 => ("雨", "Дождь", "Rain"),
            65 => ("大雨", "Сильный дождь", "Heavy rain"),
            66 | 67 => ("凍雨", "Ледяной дождь", "Freezing rain"),
            71 => ("小雪", "Небольшой снег", "Light snow"),
            73 => ("雪", "Снег", "Snow"),
            75 => ("大雪", "Сильный снег", "Heavy snow"),
            77 => ("雪粒", "Снежные зёрна", "Snow grains"),
            80 | 81 => ("陣雨", "Ливневый дождь", "Rain showers"),
            82 => ("強陣雨", "Сильный ливень", "Violent rain showers"),
            85 | 86 => ("陣雪", "Снегопад", "Snow showers"),
            95 => ("雷雨", "Гроза", "Thunderstorm"),
            96 | 99 => ("雷雨夾冰雹", "Гроза с градом", "Thunderstorm with hail"),
            _ => ("", "", ""),
        };
        if lang.starts_with("zh") {
            zh
        } else if lang.starts_with("ru") {
            ru
        } else {
            en
        }
    }
}

impl WeatherProvider for OpenMeteoProvider {
    fn name(&self) -> &'static str {
        "OpenMeteo"
    }

    fn get_locations(&self, query: &str, language: &str) -> ProviderResult<Vec<LocationData>> {
        let lang = language
            .split('-')
            .next()
            .unwrap_or("en")
            .to_ascii_lowercase();
        let url = Self::GEOCODING_URL
            .replace("{query}", &percent_encode(query))
            .replace("{lang}", &lang);
        let json = http_get(&url)?;
        Self::parse_geocoding_results(&json)
    }

    fn get_weather_report(
        &self,
        language: &str,
        location: &LocationData,
        temp_scale: TemperatureScale,
        wind_speed_scale: WindSpeedScale,
        _base_utc_offset_minutes: i32,
    ) -> ProviderResult<WeatherData> {
        let (lat, lon, embedded_city) = Self::parse_location_code(&location.code)
            .ok_or_else(|| ProviderError::InvalidLocationCode(location.code.clone()))?;
        let temp_unit = if temp_scale == TemperatureScale::Fahrenheit {
            "fahrenheit"
        } else {
            "celsius"
        };
        let wind_unit = match wind_speed_scale {
            WindSpeedScale::Mph => "mph",
            WindSpeedScale::Ms => "ms",
            WindSpeedScale::Kmh => "kmh",
        };
        let url = Self::FORECAST_URL
            .replace("{lat}", &Self::format_coordinate(lat))
            .replace("{lon}", &Self::format_coordinate(lon))
            .replace("{temp_unit}", temp_unit)
            .replace("{wind_unit}", wind_unit);
        let json = http_get(&url)?;
        let mut report = Self::parse_forecast(&json, language)?;
        report.location = location.clone();
        report.location.lat = lat;
        report.location.lon = lon;
        if report.location.city.is_empty() {
            if let Some(city) = embedded_city {
                report.location.city = city;
            }
        }
        Ok(report)
    }
}

/// 目前 Unix 時間（秒）。日/夜圖示判斷用；core 未引入 chrono，
/// 日期換算以本模組下方的小函式完成。
fn now_unix_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// days since Unix epoch → (年, 月, 日)，Howard Hinnant 的 civil 演算法。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn day_of_year(year: i64, month: u32, day: u32) -> u32 {
    const DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let mut total = day;
    for (i, &days) in DAYS.iter().enumerate() {
        if (i as u32) + 1 >= month {
            break;
        }
        total += days + u32::from(i == 1 && leap);
    }
    total
}

/// 依經緯度與日期估算日出/日落（NOAA 太陽位置近似，誤差約 1 分鐘），
/// 回傳該日 UTC 午夜起算的分鐘數（可為負或 >= 1440）。
/// 極晝回傳 `Some((f64::NEG_INFINITY, f64::INFINITY))`、極夜回傳 `None`。
fn sunrise_sunset_utc_minutes(date_days: i64, lat: f64, lon: f64) -> Option<(f64, f64)> {
    let (year, month, day) = civil_from_days(date_days);
    let doy = day_of_year(year, month, day) as f64;
    // fractional year（以正午近似，原版 SunCalculator 逐時迭代求解）
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (doy - 1.0);
    let eqtime = 229.18
        * (0.000_075 + 0.001_868 * gamma.cos()
            - 0.032_077 * gamma.sin()
            - 0.014_615 * (2.0 * gamma).cos()
            - 0.040_849 * (2.0 * gamma).sin());
    let decl = 0.006_918 - 0.399_912 * gamma.cos() + 0.070_257 * gamma.sin()
        - 0.006_758 * (2.0 * gamma).cos()
        + 0.000_907 * (2.0 * gamma).sin()
        - 0.002_697 * (3.0 * gamma).cos()
        + 0.001_48 * (3.0 * gamma).sin();
    let lat_rad = lat.to_radians();
    // 太陽中心高度 -0.833°（大氣折射 + 太陽視半徑），與原版 SunCalculator 相同門檻
    let cos_ha =
        (90.833_f64.to_radians().cos() / (lat_rad.cos() * decl.cos())) - lat_rad.tan() * decl.tan();
    if cos_ha < -1.0 {
        return Some((f64::NEG_INFINITY, f64::INFINITY)); // 極晝
    }
    if cos_ha > 1.0 {
        return None; // 極夜
    }
    let ha_deg = cos_ha.acos().to_degrees();
    let sunrise = 720.0 - 4.0 * (lon + ha_deg) - eqtime;
    let sunset = 720.0 - 4.0 * (lon - ha_deg) - eqtime;
    Some((sunrise, sunset))
}

/// 日/夜判斷，對應原版 MSN `GetWeatherPic(skycode, sunrise, sunset, baseUtcOffset)`
/// 與 Wttr `IsDay(lat, lon, baseUtcOffset)` 的比較方式：
/// 原版以 SunCalculator（Weather.Base，尚未移植，見 PARITY.md）算系統時區牆鐘
/// 日出/日落，再與 `UtcNow + baseUtcOffset` 的牆鐘時間比較；當 widget 時區與
/// 系統時區不同時結果會偏移（原版註解自承此怪癖）。
/// Rust core 無系統時區資訊，這裡以 NOAA 近似算 UTC 日出/日落瞬間，
/// `base_utc_offset_minutes` 僅用於決定牆鐘日期，比較本身等價於
/// 「widget 時區 == 系統時區」的原版行為，偏移怪癖不重現。
fn is_day_at(now_unix_seconds: i64, base_utc_offset_minutes: i32, lat: f64, lon: f64) -> bool {
    let wall_minutes = now_unix_seconds as f64 / 60.0 + base_utc_offset_minutes as f64;
    let date_days = (wall_minutes / 1440.0).floor() as i64;
    let now_minutes = now_unix_seconds as f64 / 60.0;
    // 連同前後一日一起檢查：即使呼叫端傳入的 offset 與地點時區差很多
    // （如目前 clock 傳 0），清晨/深夜跨日界時仍判斷正確。
    (-1..=1).any(|offset| {
        let day = date_days + offset;
        match sunrise_sunset_utc_minutes(day, lat, lon) {
            Some((sunrise, sunset)) => {
                let day_start = day as f64 * 1440.0;
                now_minutes > day_start + sunrise && now_minutes < day_start + sunset
            }
            None => false, // 極夜
        }
    })
}

/// 不分大小寫的 JSON 物件欄位查詢。原版以 Newtonsoft.Json 反序列化
/// `MSN/Forecast/*.cs` 模型，欄位比對不分大小寫（實際回應鍵為小寫
/// `cap`/`temp`/`coordinates.lat`，模型為 `Cap`/`Temp`/`Lat`）。
fn json_get_ci<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    value
        .as_object()?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)
}

/// JSON 數值或數字字串 → f64（Wttr j1 的數值多為字串，如 `"temp_C":"19"`；
/// 原版靠 Newtonsoft `(int)` cast 同時吃兩種型別）。
fn json_as_f64(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn json_field_f64(value: &serde_json::Value, key: &str) -> Option<f64> {
    json_get_ci(value, key).and_then(json_as_f64)
}

/// 對應 C# `(int)double`：向零截斷（非四捨五入）。
fn trunc_i32(value: f64) -> i32 {
    value.trunc() as i32
}

/// 對應 .NET `Math.Round(double)` 預設的 banker's rounding（.5 向偶數）。
fn round_half_even(value: f64) -> i32 {
    let floor = value.floor();
    let diff = value - floor;
    let rounded = if diff < 0.5 {
        floor
    } else if diff > 0.5 {
        floor + 1.0
    } else if (floor as i64) % 2 == 0 {
        floor
    } else {
        floor + 1.0
    };
    rounded as i32
}

/// MSN 供應商（移植 `Extensions/Weather/MSN/WeatherProvider.cs` 與
/// `Forecast/{Weather,Daily,Day,Source,Coordinates,Location}.cs`）。
///
/// 原版怪癖（刻意保留，見各函式註解）：搜尋溫度換算只看第一筆的
/// `degreetype`；地點不填經緯度；天氣報告的 `location` 只有城市名
/// （code/country/經緯度皆空）；`wind_speed` 永遠為 0（JSON 路徑未填
/// `WindSpd`）；無 `source` 時目前圖示為未對照的原始 icon。
pub struct MsnProvider;

impl MsnProvider {
    pub const REQUEST_FOR_LOCATION: &'static str = "https://weather.service.msn.com/find.aspx?weasearchstr={query}&culture={culture}&src=outlook";
    pub const REQUEST_FOR_CELSIUS: &'static str =
        "https://service.weather.microsoft.com/{culture}/weather/current/{code}?units=C";
    pub const REQUEST_FOR_FAHRENHEIT: &'static str =
        "https://service.weather.microsoft.com/{culture}/weather/current/{code}?units=F";
    pub const FORECAST_URL_FOR_CELSIUS: &'static str = "https://service.weather.microsoft.com/{culture}/weather/forecast/daily/{code}?units=C&nl=true";
    pub const FORECAST_URL_FOR_FAHRENHEIT: &'static str = "https://service.weather.microsoft.com/{culture}/weather/forecast/daily/{code}?units=F&nl=true";

    /// 搜尋地點並指定搜尋結果溫度單位。原版介面 `GetLocations(query, culture)`
    /// 無單位參數，靠 `Weather.Base.Shared.TemperatureScale` 全域變數由呼叫端
    /// 事先設定（`WeatherProvider.GetLocations(..., tempScale)` 寫入）；
    /// Rust trait 同樣無此參數，故另提供本函式，trait 版固定以攝氏換算
    /// （Rust 設定預設值）。僅影響搜尋列表顯示溫度，不影響天氣報告。
    pub fn get_locations_with_scale(
        &self,
        query: &str,
        language: &str,
        temp_scale: TemperatureScale,
    ) -> ProviderResult<Vec<LocationData>> {
        // 原版未對 query 做 URL 編碼（.NET Uri 會自動跳脫空白/非 ASCII）；
        // ureq 不會，故在此 percent-encode，culture 與 code 維持原樣
        // （code 如 "wc:TWXX0021" 的冒號需保留在路徑中）。
        let url = Self::REQUEST_FOR_LOCATION
            .replace("{query}", &percent_encode(query))
            .replace("{culture}", language);
        let xml = http_get(&url)?;
        Self::parse_locations_xml(&xml, temp_scale)
    }

    /// 解析 find.aspx 的 XML（原版 `GetLocations` 第一個多載）。
    /// 只處理此格式需要的子集：`<weather ...><current .../></weather>`，
    /// 屬性值做 XML entity 解碼；不驗證 well-formedness。
    pub fn parse_locations_xml(
        xml: &str,
        temp_scale: TemperatureScale,
    ) -> ProviderResult<Vec<LocationData>> {
        let mut result = Vec::new();
        // 原版怪癖：resultTempsScale 只由第一筆（未被跳過的）地點的
        // degreetype 決定，之後所有地點共用，不逐筆判斷。
        let mut result_scale: Option<TemperatureScale> = None;
        for (attrs, current_attrs) in xml_weather_elements(xml) {
            let Some(loc_string) = xml_attr(&attrs, "weatherlocationname") else {
                continue;
            };
            if loc_string.is_empty() {
                continue;
            }
            let mut location = LocationData::default();
            if let Some(comma) = loc_string.find(',') {
                location.city = loc_string[..comma].to_string();
                // 原版 Substring(IndexOf(",") + 2)：假設逗號後有空白，
                // 若無空白會吃掉國名的第一個字（保留此怪癖）。
                let rest: Vec<char> = loc_string[comma + 1..].chars().collect();
                if rest.is_empty() {
                    // 原版此時 Substring 越界拋例外，整次搜尋失敗。
                    return Err(ProviderError::Parse(format!(
                        "weatherlocationname 格式異常：{loc_string}"
                    )));
                }
                location.country = rest[1..].iter().collect();
            } else {
                location.city = loc_string.to_string();
            }
            // 原版直接取 .Value，缺屬性時 NullReference 整次搜尋失敗。
            let Some(code) = xml_attr(&attrs, "weatherlocationcode") else {
                return Err(ProviderError::Parse(
                    "weather 元素缺少 weatherlocationcode".into(),
                ));
            };
            location.code = code.to_string();
            if !location.city.is_empty() {
                // 把使用者選的地點名嵌進 code，天氣報告時還原顯示
                // （原版 issue #4：MSN 會把 wc code 解析成最近測站城市）。
                location.code.push('|');
                location.code.push_str(&location.city);
            }
            if result_scale.is_none() {
                let Some(scale) = xml_attr(&attrs, "degreetype") else {
                    return Err(ProviderError::Parse("weather 元素缺少 degreetype".into()));
                };
                result_scale = Some(if scale.eq_ignore_ascii_case("c") {
                    TemperatureScale::Celsius
                } else {
                    TemperatureScale::Fahrenheit
                });
            }
            // 原版 try/catch 包住溫度與 skycode：解析失敗時該欄位維持預設，
            // 地點仍加入結果。Rust 版以 None 表示（原版為 0）。
            if let Some(current) = &current_attrs {
                if let Some(temp) =
                    xml_attr(current, "temperature").and_then(|s| s.trim().parse::<i32>().ok())
                {
                    location.temperature = Some(Self::convert_search_temperature(
                        temp,
                        result_scale.unwrap(),
                        temp_scale,
                    ));
                }
                if let Some(skycode) =
                    xml_attr(current, "skycode").and_then(|s| s.trim().parse::<i32>().ok())
                {
                    location.sky_code = Some(Self::weather_pic(skycode));
                }
            }
            // 原版不填 Lat/Lon（XML 雖有 lat/long 屬性），維持 0。
            result.push(location);
        }
        Ok(result)
    }

    /// 搜尋結果溫度換算（原版 `WeatherConverter.FahrenheitToCelsius` /
    /// `CelsiusToFahrenheit` + `(int)` 截斷）。
    fn convert_search_temperature(
        temp: i32,
        source_scale: TemperatureScale,
        target_scale: TemperatureScale,
    ) -> i32 {
        match (source_scale, target_scale) {
            (TemperatureScale::Fahrenheit, TemperatureScale::Celsius) => {
                trunc_i32((temp as f64 - 32.0) * 5.0 / 9.0)
            }
            (TemperatureScale::Celsius, TemperatureScale::Fahrenheit) => {
                trunc_i32(temp as f64 * 9.0 / 5.0 + 32.0)
            }
            _ => temp,
        }
    }

    /// 拆 location code 的 `code|pickedCity`（原版 `GetWeatherReport` 開頭）。
    pub fn split_location_code(code: &str) -> (&str, Option<&str>) {
        match code.split_once('|') {
            Some((code, picked)) => (code, Some(picked)),
            None => (code, None),
        }
    }

    /// 解析 current JSON（`responses[0].weather[0].current` 與
    /// `responses[0].source`，原版 `Forecast.Weather` / `Source` 模型）。
    /// 缺 current 時原版回傳 null，Rust 版回傳 Parse 錯誤。
    pub fn parse_current(
        json: &str,
        picked_city: Option<&str>,
        base_utc_offset_minutes: i32,
    ) -> ProviderResult<WeatherData> {
        Self::parse_current_at(
            json,
            picked_city,
            base_utc_offset_minutes,
            now_unix_seconds(),
        )
    }

    fn parse_current_at(
        json: &str,
        picked_city: Option<&str>,
        base_utc_offset_minutes: i32,
        now_unix_seconds: i64,
    ) -> ProviderResult<WeatherData> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let response = value
            .get("responses")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let current = response
            .and_then(|r| r.get("weather"))
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|w| json_get_ci(w, "current"))
            .ok_or_else(|| ProviderError::Parse("缺少 responses[0].weather[0].current".into()))?;
        // 欄位缺失時 Newtonsoft 給模型預設值（0 / null），照此處理。
        let icon = json_field_f64(current, "icon").map(trunc_i32).unwrap_or(0);
        let mut report = WeatherData {
            temperature: json_field_f64(current, "temp").map(trunc_i32).unwrap_or(0),
            feels_like: json_field_f64(current, "feels").map(trunc_i32).unwrap_or(0),
            humidity: json_field_f64(current, "rh").map(trunc_i32).unwrap_or(0),
            // 原版 JSON 路徑從未填 WindSpeed（模型有 WindSpd 欄位但未使用），
            // 永遠為 0，windSpeedScale 參數亦被忽略（保留此怪癖）。
            wind_speed: 0,
            current: ForecastData {
                text: json_get_ci(current, "cap")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                sky_code: icon,
                ..ForecastData::default()
            },
            ..WeatherData::default()
        };
        if let Some(picked) = picked_city.filter(|s| !s.is_empty()) {
            report.location.city = picked.to_string();
        }
        if let Some(source) = response.and_then(|r| json_get_ci(r, "source")) {
            // 原版：Coordinates 預設 (0,0) 且檢查的是 != Double.MinValue，
            // 故缺座標時仍以 (0,0) 算日出日落，4:00/22:00 備援實際不會觸發。
            let coordinates = json_get_ci(source, "coordinates");
            let lat = coordinates
                .and_then(|c| json_field_f64(c, "lat"))
                .unwrap_or(0.0);
            let lon = coordinates
                .and_then(|c| json_field_f64(c, "lon"))
                .unwrap_or(0.0);
            let is_day = is_day_at(now_unix_seconds, base_utc_offset_minutes, lat, lon);
            report.current.sky_code = Self::weather_pic_day_night(icon, is_day);
            if report.location.city.is_empty() {
                if let Some(name) = json_get_ci(source, "location")
                    .and_then(|l| json_get_ci(l, "name"))
                    .and_then(|v| v.as_str())
                {
                    report.location.city = name.to_string();
                }
            }
            // 原版不把 source 座標寫回 Location，經緯度維持 0。
        }
        // 無 source 時 sky_code 維持未對照的原始 icon（原版怪癖）。
        // report.location 除 city 外皆為預設值：原版 `if (Location == null)`
        // 永不成立（WeatherData 建構子已初始化），故不回填輸入 location。
        Ok(report)
    }

    /// 解析 forecast daily JSON（`responses[0].weather[0].days`）。
    /// 無 days 時回傳 `Ok(None)`（原版回傳無預報的報告）；
    /// 最多取 5 天（原版 `i < 5`），文字取 `daily.day.cap`，
    /// 圖示以白天版對照 `daily.icon`。
    pub fn parse_forecast(json: &str) -> ProviderResult<Option<Vec<ForecastData>>> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let Some(days) = value
            .get("responses")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|r| r.get("weather"))
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|w| json_get_ci(w, "days"))
            .and_then(|v| v.as_array())
        else {
            return Ok(None);
        };
        let mut forecast = Vec::new();
        for day in days.iter().take(5) {
            let daily = json_get_ci(day, "daily");
            let field = |key: &str| {
                daily
                    .and_then(|d| json_field_f64(d, key))
                    .map(trunc_i32)
                    .unwrap_or(0)
            };
            forecast.push(ForecastData {
                high_temperature: field("tempHi"),
                low_temperature: field("tempLo"),
                sky_code: Self::weather_pic(field("icon")),
                text: daily
                    .and_then(|d| json_get_ci(d, "day"))
                    .and_then(|d| json_get_ci(d, "cap"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                url: None,
            });
        }
        Ok(Some(forecast))
    }

    /// MSN sky code / icon → 內部天氣圖編號（原版簡單版 `GetWeatherPic(int)`，
    /// 搜尋結果與每日預報用）。注意與日/夜版不完全一致：如 31 在此落入
    /// default 回 1（原版即如此）。
    pub fn weather_pic(skycode: i32) -> i32 {
        match skycode {
            1 | 3 | 4 => 3,
            5 => 6,
            19 | 23 => 13,
            50 | 8 => 12,
            48 => 11,
            27 => 15,
            28 => 4,
            30 => 2,
            14 => 18,
            20 => 24,
            15 => 22,
            _ => 1,
        }
    }

    /// 日/夜版 `GetWeatherPic(int, sunrise, sunset, baseUtcOffset)` 的對照表；
    /// 日/夜判斷本身見 [`is_day_at`]。
    pub fn weather_pic_day_night(skycode: i32, is_day: bool) -> i32 {
        match skycode {
            1 | 3 | 4 => {
                if is_day {
                    3
                } else {
                    35
                }
            }
            5 | 31 => {
                if is_day {
                    6
                } else {
                    38
                }
            }
            19 | 23 => {
                if is_day {
                    13
                } else {
                    40
                }
            }
            50 | 8 => 12,
            48 => {
                if is_day {
                    11
                } else {
                    37
                }
            }
            27 => 15,
            28 => {
                if is_day {
                    4
                } else {
                    36
                }
            }
            30 => {
                if is_day {
                    2
                } else {
                    34
                }
            }
            14 => 18,
            20 => 24,
            15 => 22,
            _ => {
                if is_day {
                    1
                } else {
                    33
                }
            }
        }
    }

    /// 由 MSN wind display 字串偵測風速單位（原版 `DetectWindSpeedScale`；
    /// JSON 路徑未使用，保留供對照與舊 XML 路徑參考）。
    pub fn detect_wind_speed_scale(wind_display: &str) -> WindSpeedScale {
        if wind_display.contains("km/h") || wind_display.contains("км/ч") {
            WindSpeedScale::Kmh
        } else if wind_display.contains("m/s") || wind_display.contains("м/с") {
            WindSpeedScale::Ms
        } else if wind_display.contains("mph") {
            WindSpeedScale::Mph
        } else {
            WindSpeedScale::Kmh
        }
    }
}

impl WeatherProvider for MsnProvider {
    fn name(&self) -> &'static str {
        "MSN"
    }

    fn get_locations(&self, query: &str, language: &str) -> ProviderResult<Vec<LocationData>> {
        // trait 無溫度單位參數，固定攝氏（見 get_locations_with_scale 說明）。
        self.get_locations_with_scale(query, language, TemperatureScale::Celsius)
    }

    fn get_weather_report(
        &self,
        language: &str,
        location: &LocationData,
        temp_scale: TemperatureScale,
        _wind_speed_scale: WindSpeedScale, // 原版 JSON 路徑忽略風速單位，wind_speed 恆為 0
        base_utc_offset_minutes: i32,
    ) -> ProviderResult<WeatherData> {
        let (location_code, picked_city) = Self::split_location_code(&location.code);
        let current_url = if temp_scale == TemperatureScale::Celsius {
            Self::REQUEST_FOR_CELSIUS
        } else {
            Self::REQUEST_FOR_FAHRENHEIT
        }
        .replace("{culture}", language)
        .replace("{code}", location_code);
        // 原版抓取失敗/空回應回傳 null；Rust 版以 Err 表示。
        let json = http_get(&current_url)?;
        if json.is_empty() {
            return Err(ProviderError::Parse("MSN current 回應為空".into()));
        }
        let mut report = Self::parse_current(&json, picked_city, base_utc_offset_minutes)?;

        let forecast_url = if temp_scale == TemperatureScale::Celsius {
            Self::FORECAST_URL_FOR_CELSIUS
        } else {
            Self::FORECAST_URL_FOR_FAHRENHEIT
        }
        .replace("{culture}", language)
        .replace("{code}", location_code);
        // 原版：預報抓取失敗（GetWebPageContent 回空字串）或無 days 時，
        // 回傳無預報的報告；但預報 JSON 本身損壞時例外被外層 catch，
        // 整份報告回傳 null，故解析錯誤在此向上傳播。
        match http_get(&forecast_url) {
            Ok(json) if !json.is_empty() => {
                if let Some(forecast) = Self::parse_forecast(&json)? {
                    report.forecast_list = forecast;
                }
            }
            _ => {}
        }
        Ok(report)
    }
}

/// 取 XML 屬性值（屬性名不分大小寫與否依原版 XElement.Attribute 為
/// 大小寫敏感，這裡精確比對）。
type XmlAttrs = Vec<(String, String)>;

fn xml_attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// 掃出所有 `<weather ...>` 元素及其 `<current ...>` 子元素屬性。
/// 原版取根元素直屬子元素 `xml.Elements("weather")`；find.aspx 回應即此
/// 結構，掃描全部 weather 元素等價（`<weatherdata>` 根元素會被排除）。
fn xml_weather_elements(xml: &str) -> Vec<(XmlAttrs, Option<XmlAttrs>)> {
    let mut elements = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<weather") {
        let after_name = &rest[start + "<weather".len()..];
        // 排除 <weatherdata> 等同前綴元素：名稱後須為空白、'/' 或 '>'
        if !after_name.starts_with([' ', '\t', '\r', '\n', '/', '>']) {
            rest = after_name;
            continue;
        }
        let Some((attrs, self_closing, consumed)) = parse_xml_start_tag(after_name) else {
            break;
        };
        rest = &after_name[consumed..];
        if self_closing {
            elements.push((attrs, None));
            continue;
        }
        let (inner, after) = match rest.find("</weather>") {
            Some(end) => (&rest[..end], &rest[end + "</weather>".len()..]),
            None => (rest, ""),
        };
        let current_attrs = inner.find("<current").and_then(|pos| {
            let after_current = &inner[pos + "<current".len()..];
            if after_current.starts_with([' ', '\t', '\r', '\n', '/', '>']) {
                parse_xml_start_tag(after_current).map(|(attrs, _, _)| attrs)
            } else {
                None
            }
        });
        elements.push((attrs, current_attrs));
        rest = after;
    }
    elements
}

/// 解析 start tag 的屬性（輸入為元素名之後的文字），回傳
/// (屬性, 是否 self-closing, 消耗字元數含 '>')。屬性值支援單/雙引號
/// 與 XML entity 解碼。
fn parse_xml_start_tag(s: &str) -> Option<(XmlAttrs, bool, usize)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut attrs = Vec::new();
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'>' {
            return Some((attrs, false, i + 1));
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'>') {
            return Some((attrs, true, i + 2));
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &s[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') {
            // 無值屬性（非合法 XML）：跳過，避免無限迴圈
            if name.is_empty() {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let quote = *bytes.get(i)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        i += 1;
        let value_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let raw_value = &s[value_start..i];
        i += 1; // 結尾引號
        attrs.push((name.to_string(), xml_decode_entities(raw_value)));
    }
}

fn xml_decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let Some(semi) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| {
                    entity
                        .strip_prefix('#')
                        .and_then(|dec| dec.parse::<u32>().ok())
                })
                .and_then(char::from_u32),
        };
        match decoded {
            Some(ch) => out.push(ch),
            None => out.push_str(&tail[..=semi]),
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}

/// Wttr 供應商（移植 `Extensions/Weather/Wttr/{WeatherProvider,WttrCore}.cs`，
/// wttr.in `?format=j1`）。
///
/// 原版怪癖（刻意保留）：搜尋只回一個候選（wttr.in 自行解析最佳地點，
/// 如 Taipei 解析成 nearest_area 的 "Lunganpo"）；搜尋失敗回空清單而非
/// 錯誤；天氣報告的 `location` 為輸入地點（僅補城市名），不以回應的
/// nearest_area 更新經緯度/國家；語言只取兩字母（zh-TW → `lang=zh`）。
pub struct WttrProvider;

/// Wttr j1 解析結果（原版 `WttrCore.Report`）。
#[derive(Debug, Clone, Default)]
pub struct WttrReport {
    pub city: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
    pub temperature: i32,
    pub feels_like: i32,
    pub humidity: i32,
    pub wind_speed: i32,
    /// WWO weather code（尚未對照成內部圖編號）。
    pub weather_code: i32,
    pub text: String,
    pub days: Vec<WttrReportDay>,
}

/// Wttr 單日預報（原版 `WttrCore.ReportDay`）。
#[derive(Debug, Clone, Default)]
pub struct WttrReportDay {
    pub high_temperature: i32,
    pub low_temperature: i32,
    pub weather_code: i32,
    pub text: String,
}

impl WttrProvider {
    pub const REPORT_URL: &'static str = "https://wttr.in/{query}?format=j1&lang={lang}";

    /// Location code 格式 "lat,lon,city"，與 OpenMeteo 相同（原版 WttrCore
    /// 與 OpenMeteoCore 各有一份相同實作）。
    pub fn make_location_code(lat: f64, lon: f64, city: &str) -> String {
        OpenMeteoProvider::make_location_code(lat, lon, city)
    }

    /// 解析 location code（原版 `WttrCore.TryParseLocationCode`）。
    pub fn parse_location_code(code: &str) -> Option<(f64, f64, Option<String>)> {
        OpenMeteoProvider::parse_location_code(code)
    }

    /// 搜尋地點並指定結果溫度單位（原版靠 `Shared.TemperatureScale`，
    /// 見 [`MsnProvider::get_locations_with_scale`] 說明）。
    /// wttr.in 自行解析查詢，搜尋只回傳單一候選；抓取/解析失敗時
    /// 原版回傳空清單（非錯誤），照此保留。
    pub fn get_locations_with_scale(
        &self,
        query: &str,
        language: &str,
        temp_scale: TemperatureScale,
    ) -> ProviderResult<Vec<LocationData>> {
        let query = query.trim();
        // 原版 Uri.EscapeDataString(query.Trim())
        let report = match self.fetch_report(
            &percent_encode(query),
            language,
            temp_scale,
            WindSpeedScale::Kmh,
        ) {
            Ok(report) => report,
            Err(_) => return Ok(Vec::new()),
        };
        let city = if report.city.is_empty() {
            query.to_string()
        } else {
            report.city.clone()
        };
        let is_day = Self::is_day(report.lat, report.lon, 0, now_unix_seconds());
        Ok(vec![LocationData {
            code: Self::make_location_code(report.lat, report.lon, &city),
            city,
            country: report.country.clone(),
            lat: report.lat,
            lon: report.lon,
            temperature: Some(report.temperature),
            sky_code: Some(Self::weather_pic(report.weather_code, is_day)),
        }])
    }

    fn fetch_report(
        &self,
        url_location: &str,
        language: &str,
        temp_scale: TemperatureScale,
        wind_speed_scale: WindSpeedScale,
    ) -> ProviderResult<WttrReport> {
        let lang = two_letter_language(language);
        let url = Self::REPORT_URL
            .replace("{query}", url_location)
            .replace("{lang}", &lang);
        let json = http_get(&url)?;
        if json.is_empty() {
            return Err(ProviderError::Parse("wttr.in 回應為空".into()));
        }
        Self::parse_report(&json, temp_scale, wind_speed_scale, &lang)
    }

    /// 解析 j1 回應（原版 `WttrCore.ParseReport`）。
    /// `two_letter_lang` 為兩字母語言碼（如 "zh"），用於取 `lang_xx` 文字。
    /// 缺 `current_condition` 或必要欄位時原版回傳 null/拋例外，
    /// Rust 版回傳 Parse 錯誤。
    pub fn parse_report(
        json: &str,
        temp_scale: TemperatureScale,
        wind_speed_scale: WindSpeedScale,
        two_letter_lang: &str,
    ) -> ProviderResult<WttrReport> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| ProviderError::Parse(e.to_string()))?;
        let fahrenheit = temp_scale == TemperatureScale::Fahrenheit;
        let current = value
            .get("current_condition")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .ok_or_else(|| ProviderError::Parse("缺少 current_condition[0]".into()))?;
        let required_i32 = |obj: &serde_json::Value, key: &str| -> ProviderResult<i32> {
            json_field_f64(obj, key)
                .map(trunc_i32)
                .ok_or_else(|| ProviderError::Parse(format!("缺少或無法解析欄位 {key}")))
        };
        let mut report = WttrReport {
            temperature: required_i32(current, if fahrenheit { "temp_F" } else { "temp_C" })?,
            feels_like: required_i32(
                current,
                if fahrenheit {
                    "FeelsLikeF"
                } else {
                    "FeelsLikeC"
                },
            )?,
            humidity: required_i32(current, "humidity")?,
            wind_speed: Self::convert_wind(current, wind_speed_scale)?,
            weather_code: required_i32(current, "weatherCode")?,
            text: Self::localized_text(current, two_letter_lang),
            ..WttrReport::default()
        };
        if let Some(area) = value
            .get("nearest_area")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
        {
            report.city = first_value(area, "areaName").unwrap_or_default();
            report.country = first_value(area, "country").unwrap_or_default();
            report.lat = json_field_f64(area, "latitude").unwrap_or(0.0);
            report.lon = json_field_f64(area, "longitude").unwrap_or(0.0);
        }
        if let Some(days) = value.get("weather").and_then(|v| v.as_array()) {
            for day in days {
                let mut report_day = WttrReportDay {
                    high_temperature: required_i32(
                        day,
                        if fahrenheit { "maxtempF" } else { "maxtempC" },
                    )?,
                    low_temperature: required_i32(
                        day,
                        if fahrenheit { "mintempF" } else { "mintempC" },
                    )?,
                    ..WttrReportDay::default()
                };
                // j1 無日層級狀況：取中午時段（hourly[4]，即 12:00）為代表；
                // 時段不足時取中間時段；完全沒有 hourly 時用目前狀況。
                let hourly = day.get("hourly").and_then(|v| v.as_array());
                let noon = hourly.and_then(|h| {
                    if h.len() > 4 {
                        h.get(4)
                    } else if !h.is_empty() {
                        h.get(h.len() / 2)
                    } else {
                        None
                    }
                });
                match noon {
                    Some(noon) => {
                        report_day.weather_code = required_i32(noon, "weatherCode")?;
                        report_day.text = Self::localized_text(noon, two_letter_lang);
                    }
                    None => {
                        report_day.weather_code = report.weather_code;
                        report_day.text = report.text.clone();
                    }
                }
                report.days.push(report_day);
            }
        }
        Ok(report)
    }

    fn convert_wind(
        current: &serde_json::Value,
        wind_speed_scale: WindSpeedScale,
    ) -> ProviderResult<i32> {
        let required = |key: &str| {
            json_field_f64(current, key)
                .map(trunc_i32)
                .ok_or_else(|| ProviderError::Parse(format!("缺少或無法解析欄位 {key}")))
        };
        match wind_speed_scale {
            WindSpeedScale::Mph => required("windspeedMiles"),
            WindSpeedScale::Kmh => required("windspeedKmph"),
            // 原版 (int)Math.Round(kmh / 3.6)，Math.Round 為 banker's rounding
            WindSpeedScale::Ms => Ok(round_half_even(required("windspeedKmph")? as f64 / 3.6)),
        }
    }

    /// 取在地化狀況文字（原版 `WttrCore.GetLocalizedText`）：
    /// 非英文時先找 `lang_{lang}`，找不到才用 `weatherDesc`。
    fn localized_text(condition: &serde_json::Value, two_letter_lang: &str) -> String {
        if !two_letter_lang.is_empty() && !two_letter_lang.eq_ignore_ascii_case("en") {
            let key = format!("lang_{}", two_letter_lang.to_ascii_lowercase());
            if let Some(text) = first_value(condition, &key).filter(|s| !s.is_empty()) {
                return text;
            }
        }
        first_value(condition, "weatherDesc").unwrap_or_default()
    }

    /// 日/夜判斷（原版 `IsDay`）：經緯度皆為 0 時回傳白天；
    /// 其餘見 [`is_day_at`]。搜尋時原版以系統時區 offset 呼叫，
    /// Rust 版物理等價（offset 只影響牆鐘日期），故傳 0 亦可。
    fn is_day(lat: f64, lon: f64, base_utc_offset_minutes: i32, now_unix_seconds: i64) -> bool {
        if lat == 0.0 && lon == 0.0 {
            return true;
        }
        is_day_at(now_unix_seconds, base_utc_offset_minutes, lat, lon)
    }

    /// WWO weather code → 內部天氣圖編號（原版 `WttrCore.GetWeatherPic`，
    /// 逐項對照移植）。
    pub fn weather_pic(wwo_code: i32, is_day: bool) -> i32 {
        match wwo_code {
            113 => {
                if is_day {
                    1
                } else {
                    33
                }
            } // sunny / clear
            116 => {
                if is_day {
                    2
                } else {
                    34
                }
            } // partly cloudy
            119 => {
                if is_day {
                    4
                } else {
                    36
                }
            } // cloudy
            122 => 8, // overcast
            143 | 248 | 260 => {
                if is_day {
                    11
                } else {
                    37
                }
            } // mist / fog / freezing fog
            263 | 266 | 281 | 284 | 185 | 293 | 296 | 299 | 302 => 12, // drizzle / light-moderate rain
            176 | 353 => {
                if is_day {
                    13
                } else {
                    40
                }
            } // patchy rain / light rain shower
            305 | 308 | 311 | 314 | 356 | 359 => 18, // heavy / freezing rain, torrential shower
            179 | 182 | 317 | 320 | 323 | 326 | 329 | 332 | 350 | 362 | 365 | 368 | 374 => 22, // snow / sleet / ice pellets
            227 | 230 | 335 | 338 | 371 | 377 => 24, // blowing snow / blizzard / heavy snow
            200 | 386 | 389 | 392 | 395 => 15,       // thunder
            _ => {
                if is_day {
                    1
                } else {
                    33
                }
            }
        }
    }
}

impl WeatherProvider for WttrProvider {
    fn name(&self) -> &'static str {
        "Wttr"
    }

    fn get_locations(&self, query: &str, language: &str) -> ProviderResult<Vec<LocationData>> {
        // trait 無溫度單位參數，固定攝氏（見 get_locations_with_scale 說明）。
        self.get_locations_with_scale(query, language, TemperatureScale::Celsius)
    }

    fn get_weather_report(
        &self,
        language: &str,
        location: &LocationData,
        temp_scale: TemperatureScale,
        wind_speed_scale: WindSpeedScale,
        base_utc_offset_minutes: i32,
    ) -> ProviderResult<WeatherData> {
        let (lat, lon, embedded_city) = Self::parse_location_code(&location.code)
            .ok_or_else(|| ProviderError::InvalidLocationCode(location.code.clone()))?;
        let url_location = format!(
            "{},{}",
            OpenMeteoProvider::format_coordinate(lat),
            OpenMeteoProvider::format_coordinate(lon)
        );
        let report = self.fetch_report(&url_location, language, temp_scale, wind_speed_scale)?;
        let is_day = Self::is_day(lat, lon, base_utc_offset_minutes, now_unix_seconds());
        // 原版 report.Location = 輸入 location（僅在城市為空時以 code 內嵌
        // 城市名補上），不以 nearest_area 更新經緯度/國家（保留此怪癖）。
        let mut report_location = location.clone();
        if report_location.city.is_empty() {
            if let Some(city) = embedded_city {
                report_location.city = city;
            }
        }
        Ok(WeatherData {
            location: report_location,
            temperature: report.temperature,
            feels_like: report.feels_like,
            wind_speed: report.wind_speed,
            humidity: report.humidity,
            current: ForecastData {
                text: report.text.clone(),
                sky_code: Self::weather_pic(report.weather_code, is_day),
                ..ForecastData::default()
            },
            forecast_list: report
                .days
                .iter()
                .map(|day| ForecastData {
                    high_temperature: day.high_temperature,
                    low_temperature: day.low_temperature,
                    // 每日預報圖示原版固定以白天版對照
                    sky_code: Self::weather_pic(day.weather_code, true),
                    text: day.text.clone(),
                    url: None,
                })
                .collect(),
        })
    }
}

/// 取 j1 常見的 `[{ "value": "..." }]` 陣列第一筆文字。
fn first_value(obj: &serde_json::Value, key: &str) -> Option<String> {
    json_get_ci(obj, key)?
        .as_array()?
        .first()?
        .get("value")?
        .as_str()
        .map(|s| s.to_string())
}

/// CultureInfo.TwoLetterISOLanguageName 的等價：取語言標籤第一段並小寫
/// （"zh-TW" → "zh"，原版即以此向 wttr.in 請求 lang=zh）。
fn two_letter_language(language: &str) -> String {
    language
        .split('-')
        .next()
        .unwrap_or("en")
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_code_round_trip() {
        let code = OpenMeteoProvider::make_location_code(25.033, 121.5654, "臺北");
        assert_eq!(code, "25.033,121.5654,臺北");
        let (lat, lon, city) = OpenMeteoProvider::parse_location_code(&code).unwrap();
        assert_eq!((lat, lon), (25.033, 121.5654));
        assert_eq!(city.as_deref(), Some("臺北"));
        // 城市名含逗號時保留完整名稱（原版行為）。
        let (_, _, city) =
            OpenMeteoProvider::parse_location_code("52.374,4.8897,Amsterdam, NL").unwrap();
        assert_eq!(city.as_deref(), Some("Amsterdam, NL"));
        assert!(OpenMeteoProvider::parse_location_code("MSN-code").is_none());
    }

    #[test]
    fn parse_forecast_sample() {
        let json = r#"{"current":{"temperature_2m":21.6,"apparent_temperature":20.2,"relative_humidity_2m":65,"wind_speed_10m":12.4,"weather_code":2,"is_day":1},"daily":{"weather_code":[2,61,0],"temperature_2m_max":[25.1,22.0,26.5],"temperature_2m_min":[18.0,17.2,19.0]}}"#;
        let report = OpenMeteoProvider::parse_forecast(json, "zh-TW").unwrap();
        assert_eq!(report.temperature, 22);
        assert_eq!(report.feels_like, 20);
        assert_eq!(report.humidity, 65);
        assert_eq!(report.wind_speed, 12);
        assert_eq!(report.current.sky_code, 4);
        assert_eq!(report.current.text, "多雲時晴");
        assert_eq!(report.forecast_list.len(), 3);
        assert_eq!(report.forecast_list[1].sky_code, 12);
        assert_eq!(report.forecast_list[1].high_temperature, 22);
    }

    #[test]
    fn parse_geocoding_sample() {
        let json = r#"{"results":[{"name":"臺北","country":"臺灣","latitude":25.033,"longitude":121.5654}]}"#;
        let locations = OpenMeteoProvider::parse_geocoding_results(json).unwrap();
        assert_eq!(locations.len(), 1);
        assert_eq!(locations[0].code, "25.033,121.5654,臺北");
    }

    #[test]
    fn wmo_pic_mapping_matches_original() {
        assert_eq!(OpenMeteoProvider::weather_pic(0, true), 1);
        assert_eq!(OpenMeteoProvider::weather_pic(0, false), 33);
        assert_eq!(OpenMeteoProvider::weather_pic(3, true), 8);
        assert_eq!(OpenMeteoProvider::weather_pic(95, true), 15);
        assert_eq!(OpenMeteoProvider::caption(0, "en"), "Clear");
        assert_eq!(OpenMeteoProvider::caption(0, "ru"), "Ясно");
    }

    #[test]
    fn msn_parse_locations_xml_sample() {
        // 依 find.aspx 實際回應格式縮減；第二筆 degreetype=F 用來驗證
        // 「只看第一筆 degreetype」的原版怪癖。
        let xml = r#"<?xml version="1.0" encoding="utf-8"?><weatherdata><weather weatherlocationcode="wc:TWXX0021" weatherlocationname="台北, 臺北市" degreetype="C" lat="25.038" long="121.563"><current temperature="19" skycode="9" skytext="小雨" /></weather><weather weatherlocationcode="wc:TWXX0021" weatherlocationname="臺北市" degreetype="F" lat="25.082" long="121.553"><current temperature="20" skycode="19" /></weather><weather weatherlocationcode="wc:XX" weatherlocationname="" degreetype="C"><current temperature="1" skycode="30" /></weather></weatherdata>"#;
        let locations = MsnProvider::parse_locations_xml(xml, TemperatureScale::Celsius).unwrap();
        assert_eq!(locations.len(), 2); // 空名稱跳過
        assert_eq!(locations[0].city, "台北");
        assert_eq!(locations[0].country, "臺北市");
        assert_eq!(locations[0].code, "wc:TWXX0021|台北");
        assert_eq!(locations[0].temperature, Some(19));
        assert_eq!(locations[0].sky_code, Some(1)); // skycode 9 落入 default
        assert_eq!((locations[0].lat, locations[0].lon), (0.0, 0.0)); // 原版不填經緯度
        assert_eq!(locations[1].city, "臺北市");
        assert_eq!(locations[1].country, "");
        assert_eq!(locations[1].temperature, Some(20)); // 共用第一筆的 C，不做 F→C
        assert_eq!(locations[1].sky_code, Some(13));
        // 目標華氏：來源以第一筆 C 換算，19C → 66F（截斷）、20C → 68F
        let locations =
            MsnProvider::parse_locations_xml(xml, TemperatureScale::Fahrenheit).unwrap();
        assert_eq!(locations[0].temperature, Some(66));
        assert_eq!(locations[1].temperature, Some(68));
    }

    #[test]
    fn msn_parse_locations_xml_quirks() {
        // 逗號後無空白：原版 Substring(+2) 吃掉國名第一字
        let xml = r#"<weatherdata><weather weatherlocationcode="wc:A" weatherlocationname="Taipei,Taiwan" degreetype="F"><current temperature="68" skycode="30" /></weather></weatherdata>"#;
        let locations = MsnProvider::parse_locations_xml(xml, TemperatureScale::Celsius).unwrap();
        assert_eq!(locations[0].country, "aiwan");
        assert_eq!(locations[0].temperature, Some(20)); // 68F → 20C
        assert_eq!(locations[0].sky_code, Some(2));
        // entity 解碼
        let xml = r#"<weatherdata><weather weatherlocationcode="wc:B" weatherlocationname="A &amp; B, C" degreetype="C"><current temperature="x" skycode="y" /></weather></weatherdata>"#;
        let locations = MsnProvider::parse_locations_xml(xml, TemperatureScale::Celsius).unwrap();
        assert_eq!(locations[0].city, "A & B");
        assert_eq!(locations[0].temperature, None); // 原版 try/catch 後維持預設
        assert_eq!(locations[0].sky_code, None);
        // 缺 weatherlocationcode：原版 NullReference 整次失敗
        let xml =
            r#"<weatherdata><weather weatherlocationname="Taipei" degreetype="C" /></weatherdata>"#;
        assert!(MsnProvider::parse_locations_xml(xml, TemperatureScale::Celsius).is_err());
    }

    #[test]
    fn msn_weather_pic_mappings() {
        assert_eq!(MsnProvider::weather_pic(1), 3);
        assert_eq!(MsnProvider::weather_pic(5), 6);
        assert_eq!(MsnProvider::weather_pic(19), 13);
        assert_eq!(MsnProvider::weather_pic(50), 12);
        assert_eq!(MsnProvider::weather_pic(48), 11);
        assert_eq!(MsnProvider::weather_pic(27), 15);
        assert_eq!(MsnProvider::weather_pic(28), 4);
        assert_eq!(MsnProvider::weather_pic(30), 2);
        assert_eq!(MsnProvider::weather_pic(14), 18);
        assert_eq!(MsnProvider::weather_pic(20), 24);
        assert_eq!(MsnProvider::weather_pic(15), 22);
        // 簡單版無 31 的對照（日/夜版有），落入 default（原版怪癖）
        assert_eq!(MsnProvider::weather_pic(31), 1);
        assert_eq!(MsnProvider::weather_pic_day_night(31, true), 6);
        assert_eq!(MsnProvider::weather_pic_day_night(31, false), 38);
        assert_eq!(MsnProvider::weather_pic_day_night(1, false), 35);
        assert_eq!(MsnProvider::weather_pic_day_night(30, false), 34);
        assert_eq!(MsnProvider::weather_pic_day_night(32, true), 1);
        assert_eq!(MsnProvider::weather_pic_day_night(32, false), 33);
        assert_eq!(
            MsnProvider::detect_wind_speed_scale("19 km/h"),
            WindSpeedScale::Kmh
        );
        assert_eq!(
            MsnProvider::detect_wind_speed_scale("5 м/с"),
            WindSpeedScale::Ms
        );
        assert_eq!(
            MsnProvider::detect_wind_speed_scale("10 mph"),
            WindSpeedScale::Mph
        );
        assert_eq!(
            MsnProvider::detect_wind_speed_scale("19 公里/小時"),
            WindSpeedScale::Kmh
        );
    }

    #[test]
    fn msn_parse_current_sample() {
        // 依 service.weather.microsoft.com 實際回應格式縮減（鍵為小寫）
        let json = r#"{"responses":[{"weather":[{"current":{"cap":"多雲","feels":15.9,"rh":85.0,"icon":30,"temp":19.9,"windSpd":21.0}}],"source":{"coordinates":{"lat":25.05,"lon":121.517},"location":{"Name":"Zhongzheng Qu"}}}]}"#;
        // 2026-12-17 12:00 Asia/Taipei = 04:00 UTC，白天
        let noon_taipei = 1_797_480_000; // 2026-12-17T04:00:00Z
        let report = MsnProvider::parse_current_at(json, Some("台北"), 480, noon_taipei).unwrap();
        assert_eq!(report.temperature, 19); // (int) 截斷，非四捨五入
        assert_eq!(report.feels_like, 15);
        assert_eq!(report.humidity, 85);
        assert_eq!(report.wind_speed, 0); // 原版未填 WindSpeed
        assert_eq!(report.current.text, "多雲");
        assert_eq!(report.current.sky_code, 2); // icon 30 白天
        assert_eq!(report.location.city, "台北"); // picked city 優先
        assert_eq!(report.location.code, ""); // 原版不回填輸入 location
        assert_eq!((report.location.lat, report.location.lon), (0.0, 0.0));
        // 夜間（2026-12-17 21:34 Asia/Taipei = 13:34 UTC）：icon 30 → 34
        let night_taipei = noon_taipei + 9 * 3600 + 34 * 60;
        let report = MsnProvider::parse_current_at(json, None, 480, night_taipei).unwrap();
        assert_eq!(report.current.sky_code, 34);
        assert_eq!(report.location.city, "Zhongzheng Qu"); // 無 picked 時用 source 名稱
    }

    #[test]
    fn msn_parse_current_without_source_keeps_raw_icon() {
        let json = r#"{"responses":[{"weather":[{"current":{"cap":"晴","feels":-2.9,"rh":40,"icon":30,"temp":-1.9}}]}]}"#;
        let report = MsnProvider::parse_current_at(json, None, 480, 1_797_480_000).unwrap();
        assert_eq!(report.current.sky_code, 30); // 無 source 不對照（原版怪癖）
        assert_eq!(report.temperature, -1); // 向零截斷
        assert_eq!(report.feels_like, -2);
        assert_eq!(report.location.city, "");
        // 缺 current → 錯誤（原版回傳 null）
        assert!(MsnProvider::parse_current_at(r#"{"responses":[]}"#, None, 480, 0).is_err());
        assert_eq!(
            MsnProvider::split_location_code("wc:TWXX0021|台北"),
            ("wc:TWXX0021", Some("台北"))
        );
        assert_eq!(
            MsnProvider::split_location_code("wc:TWXX0021"),
            ("wc:TWXX0021", None)
        );
    }

    #[test]
    fn msn_parse_forecast_sample() {
        let day = |cap: &str, icon: i32, hi: f64, lo: f64| {
            format!(
                r#"{{"daily":{{"day":{{"cap":"{cap}","icon":{icon}}},"icon":{icon},"tempHi":{hi},"tempLo":{lo}}}}}"#
            )
        };
        let days = [
            day("大雨", 22, 21.9, 19.1),
            day("小陣雨", 19, 26.0, 20.0),
            day("下雨", 23, 23.0, 14.0),
            day("晴", 30, 25.0, 15.0),
            day("多雲", 28, 24.0, 16.0),
            day("第六天", 30, 24.0, 16.0),
        ]
        .join(",");
        let json = format!(r#"{{"responses":[{{"weather":[{{"days":[{days}]}}]}}]}}"#);
        let forecast = MsnProvider::parse_forecast(&json).unwrap().unwrap();
        assert_eq!(forecast.len(), 5); // 原版最多 5 天
        assert_eq!(forecast[0].text, "大雨");
        assert_eq!(forecast[0].high_temperature, 21);
        assert_eq!(forecast[0].low_temperature, 19);
        assert_eq!(forecast[0].sky_code, 1); // icon 22 無對照 → default
        assert_eq!(forecast[1].sky_code, 13);
        assert_eq!(forecast[3].sky_code, 2);
        // 無 days → None（呼叫端回傳無預報報告）
        assert!(
            MsnProvider::parse_forecast(r#"{"responses":[{"weather":[{}]}]}"#)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn wttr_parse_report_sample() {
        // 依 wttr.in j1 實際回應格式縮減（數值為字串）
        let json = r#"{"current_condition":[{"temp_C":"19","temp_F":"66","FeelsLikeC":"18","FeelsLikeF":"64","humidity":"93","weatherCode":"266","windspeedKmph":"9","windspeedMiles":"6","weatherDesc":[{"value":"Light drizzle"}],"lang_zh":[{"value":"毛毛雨"}]}],"nearest_area":[{"areaName":[{"value":"Lunganpo"}],"country":[{"value":"Taiwan"}],"latitude":"25.033","longitude":"121.533"}],"weather":[{"maxtempC":"21","maxtempF":"70","mintempC":"18","mintempF":"64","hourly":[{"weatherCode":"113","weatherDesc":[{"value":"Sunny"}]},{"weatherCode":"113","weatherDesc":[{"value":"Sunny"}]},{"weatherCode":"116","weatherDesc":[{"value":"Partly cloudy"}]},{"weatherCode":"116","weatherDesc":[{"value":"Partly cloudy"}]},{"weatherCode":"308","weatherDesc":[{"value":"Heavy rain"}],"lang_zh":[{"value":"大雨"}]}]},{"maxtempC":"26","maxtempF":"79","mintempC":"20","mintempF":"68","hourly":[]}]}"#;
        let report =
            WttrProvider::parse_report(json, TemperatureScale::Celsius, WindSpeedScale::Ms, "zh")
                .unwrap();
        assert_eq!(report.temperature, 19);
        assert_eq!(report.feels_like, 18);
        assert_eq!(report.humidity, 93);
        assert_eq!(report.wind_speed, 2); // 9 km/h / 3.6 = 2.5，banker's rounding → 2
        assert_eq!(report.weather_code, 266);
        assert_eq!(report.text, "毛毛雨"); // lang_zh 優先
        assert_eq!(report.city, "Lunganpo");
        assert_eq!(report.country, "Taiwan");
        assert_eq!((report.lat, report.lon), (25.033, 121.533));
        assert_eq!(report.days.len(), 2);
        assert_eq!(report.days[0].high_temperature, 21);
        assert_eq!(report.days[0].weather_code, 308); // hourly[4] 中午時段
        assert_eq!(report.days[0].text, "大雨");
        assert_eq!(report.days[1].weather_code, 266); // 無 hourly 用目前狀況
        assert_eq!(report.days[1].text, "毛毛雨");
        // 華氏 + mph
        let report = WttrProvider::parse_report(
            json,
            TemperatureScale::Fahrenheit,
            WindSpeedScale::Mph,
            "en",
        )
        .unwrap();
        assert_eq!(report.temperature, 66);
        assert_eq!(report.wind_speed, 6);
        assert_eq!(report.text, "Light drizzle"); // en 不找 lang_en
        // 缺 current_condition → 錯誤
        assert!(
            WttrProvider::parse_report("{}", TemperatureScale::Celsius, WindSpeedScale::Kmh, "zh")
                .is_err()
        );
        assert_eq!(
            WttrProvider::make_location_code(25.033, 121.533, "Lunganpo"),
            "25.033,121.533,Lunganpo"
        );
    }

    #[test]
    fn wttr_weather_pic_mapping() {
        assert_eq!(WttrProvider::weather_pic(113, true), 1);
        assert_eq!(WttrProvider::weather_pic(113, false), 33);
        assert_eq!(WttrProvider::weather_pic(116, false), 34);
        assert_eq!(WttrProvider::weather_pic(119, true), 4);
        assert_eq!(WttrProvider::weather_pic(122, false), 8);
        assert_eq!(WttrProvider::weather_pic(248, false), 37);
        assert_eq!(WttrProvider::weather_pic(266, true), 12);
        assert_eq!(WttrProvider::weather_pic(176, false), 40);
        assert_eq!(WttrProvider::weather_pic(308, true), 18);
        assert_eq!(WttrProvider::weather_pic(326, true), 22);
        assert_eq!(WttrProvider::weather_pic(230, true), 24);
        assert_eq!(WttrProvider::weather_pic(389, true), 15);
        assert_eq!(WttrProvider::weather_pic(999, false), 33);
    }

    #[test]
    fn day_night_taipei() {
        // 2026-12-17 臺北日出約 06:32、日落約 17:07（MSN almanac）
        let noon_taipei = 1_797_480_000; // 2026-12-17T04:00:00Z = 12:00 Taipei
        assert!(is_day_at(noon_taipei, 480, 25.033, 121.565));
        assert!(!is_day_at(noon_taipei + 9 * 3600, 480, 25.033, 121.565)); // 21:00 Taipei
        assert!(!is_day_at(noon_taipei - 9 * 3600, 480, 25.033, 121.565)); // 03:00 Taipei
        // offset 傳 0 時清晨（隔日 07:00 Taipei = 前日 23:00 UTC）仍為白天
        assert!(is_day_at(noon_taipei + 19 * 3600, 0, 25.033, 121.565));
        // Wttr 原版：經緯度皆 0 視為白天
        assert!(WttrProvider::is_day(0.0, 0.0, 480, noon_taipei + 9 * 3600));
    }
}
