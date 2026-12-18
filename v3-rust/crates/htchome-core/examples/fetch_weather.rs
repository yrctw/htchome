//! 手動驗證天氣供應商真實抓取：
//! `cargo run -p htchome-core --example fetch_weather -- [openmeteo|msn|wttr] [query]`
//! 預設 openmeteo / Taipei。搜尋不到地點或抓取失敗時以非零狀態結束，
//! 不以假資料冒充。
use htchome_core::providers::{MsnProvider, OpenMeteoProvider, WeatherProvider, WttrProvider};
use htchome_core::weather::{TemperatureScale, WindSpeedScale};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let provider_name = args.first().map(|s| s.to_ascii_lowercase());
    let query = args.get(1).map(|s| s.as_str()).unwrap_or("Taipei");
    let provider: Box<dyn WeatherProvider> = match provider_name.as_deref() {
        None | Some("openmeteo") => Box::new(OpenMeteoProvider),
        Some("msn") => Box::new(MsnProvider),
        Some("wttr") => Box::new(WttrProvider),
        Some(other) => {
            eprintln!("未知供應商：{other}（可用：openmeteo、msn、wttr）");
            std::process::exit(2);
        }
    };

    let locations = match provider.get_locations(query, "zh-TW") {
        Ok(locations) => locations,
        Err(e) => {
            eprintln!("{} 搜尋 {query} 失敗：{e}", provider.name());
            std::process::exit(1);
        }
    };
    println!(
        "{} 搜尋 {query} 得到 {} 個地點",
        provider.name(),
        locations.len()
    );
    for loc in &locations {
        println!(
            "  {} / {} code={} 溫度={:?} sky_code={:?}",
            loc.city, loc.country, loc.code, loc.temperature, loc.sky_code
        );
    }
    let Some(location) = locations.first() else {
        // Wttr 搜尋失敗時依原版回傳空清單（非錯誤），在此明確指出。
        eprintln!(
            "{} 搜尋 {query} 無結果（服務可能失敗或查無地點）",
            provider.name()
        );
        std::process::exit(1);
    };

    // base_utc_offset 供 MSN/Wttr 日/夜圖示判斷；此範例以臺北 UTC+8 為準，
    // OpenMeteo 忽略此參數。正式呼叫端應傳 widget 時區的實際 offset。
    let report = match provider.get_weather_report(
        "zh-TW",
        location,
        TemperatureScale::Celsius,
        WindSpeedScale::Kmh,
        8 * 60,
    ) {
        Ok(report) => report,
        Err(e) => {
            eprintln!("{} 抓取天氣失敗：{e}", provider.name());
            std::process::exit(1);
        }
    };
    println!(
        "{}：{}° {}（sky_code={}）體感 {}° 濕度 {}% 風速 {} km/h，預報 {} 天",
        report.location.city,
        report.temperature,
        report.current.text,
        report.current.sky_code,
        report.feels_like,
        report.humidity,
        report.wind_speed,
        report.forecast_list.len()
    );
    for day in &report.forecast_list {
        println!(
            "  {} 高 {}° 低 {}° sky_code={}",
            day.text, day.high_temperature, day.low_temperature, day.sky_code
        );
    }
}
