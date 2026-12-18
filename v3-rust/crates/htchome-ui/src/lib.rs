//! 共用 GPUI 元件與嵌入資產。
//!
//! 資產（原版 png，見 `assets/NOTICE.md`）以 `include_bytes!` 嵌入 binary，
//! 透過 GPUI `AssetSource` 提供，`img("flip/base_default.png")` 即可載入，
//! 因此 .app bundle 不需另外攜帶資源檔也能顯示（打包腳本仍會把 assets 複製進
//! bundle 的 Resources 以便檢視）。

pub mod settings_ui;

use std::borrow::Cow;

use gpui::{AssetSource, Context, SharedString, Window, div, prelude::*, rgb};

/// 嵌入資產來源。
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            "flip/am.png" => Some(Cow::Borrowed(include_bytes!("../../../assets/flip/am.png"))),
            "flip/base_default.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/base_default.png"
            ))),
            "flip/digits/0.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/0.png"
            ))),
            "flip/digits/1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/1.png"
            ))),
            "flip/digits/2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/2.png"
            ))),
            "flip/digits/3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/3.png"
            ))),
            "flip/digits/4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/4.png"
            ))),
            "flip/digits/5.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/5.png"
            ))),
            "flip/digits/6.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/6.png"
            ))),
            "flip/digits/7.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/7.png"
            ))),
            "flip/digits/8.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/8.png"
            ))),
            "flip/digits/9.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/digits/9.png"
            ))),
            "flip/divider.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/divider.png"
            ))),
            "flip/flip_bg.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/flip_bg.png"
            ))),
            "flip/pm.png" => Some(Cow::Borrowed(include_bytes!("../../../assets/flip/pm.png"))),
            "flip/shadow.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/flip/shadow.png"
            ))),
            "logo.png" => Some(Cow::Borrowed(include_bytes!("../../../assets/logo.png"))),
            "weather/cloud_1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_1.png"
            ))),
            "weather/cloud_2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_2.png"
            ))),
            "weather/cloud_3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_3.png"
            ))),
            "weather/cloud_4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_4.png"
            ))),
            "weather/cloud_5.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_5.png"
            ))),
            "weather/cloud_6.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_6.png"
            ))),
            "weather/cloud_7.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_7.png"
            ))),
            "weather/cloud_8.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/cloud_8.png"
            ))),
            "weather/flare.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/flare.png"
            ))),
            "weather/humidity_lvl1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/humidity_lvl1.png"
            ))),
            "weather/humidity_lvl2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/humidity_lvl2.png"
            ))),
            "weather/humidity_lvl3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/humidity_lvl3.png"
            ))),
            "weather/humidity_lvl4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/humidity_lvl4.png"
            ))),
            "weather/layer_drop1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop1.png"
            ))),
            "weather/layer_drop2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop2.png"
            ))),
            "weather/layer_drop3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop3.png"
            ))),
            "weather/layer_drop4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop4.png"
            ))),
            "weather/layer_drop5.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop5.png"
            ))),
            "weather/layer_drop6.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop6.png"
            ))),
            "weather/layer_drop7.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/layer_drop7.png"
            ))),
            "weather/lightning_01.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/lightning_01.png"
            ))),
            "weather/lightning_02.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/lightning_02.png"
            ))),
            "weather/lightning_03.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/lightning_03.png"
            ))),
            "weather/rain_fall.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/rain_fall.png"
            ))),
            "weather/rain_wiper.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/rain_wiper.png"
            ))),
            "weather/raindrop_streaks.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/raindrop_streaks.png"
            ))),
            "weather/snowflake1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/snowflake1.png"
            ))),
            "weather/snowflake2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/snowflake2.png"
            ))),
            "weather/snowflake3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/snowflake3.png"
            ))),
            "weather/snowflake4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/snowflake4.png"
            ))),
            "weather/snowflake5.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/snowflake5.png"
            ))),
            "weather/sun.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/sun.png"
            ))),
            "weather/weather_1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_1.png"
            ))),
            "weather/weather_11.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_11.png"
            ))),
            "weather/weather_12.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_12.png"
            ))),
            "weather/weather_13.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_13.png"
            ))),
            "weather/weather_14.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_14.png"
            ))),
            "weather/weather_15.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_15.png"
            ))),
            "weather/weather_16.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_16.png"
            ))),
            "weather/weather_17.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_17.png"
            ))),
            "weather/weather_18.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_18.png"
            ))),
            "weather/weather_19.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_19.png"
            ))),
            "weather/weather_2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_2.png"
            ))),
            "weather/weather_20.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_20.png"
            ))),
            "weather/weather_21.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_21.png"
            ))),
            "weather/weather_22.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_22.png"
            ))),
            "weather/weather_23.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_23.png"
            ))),
            "weather/weather_24.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_24.png"
            ))),
            "weather/weather_25.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_25.png"
            ))),
            "weather/weather_26.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_26.png"
            ))),
            "weather/weather_29.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_29.png"
            ))),
            "weather/weather_3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_3.png"
            ))),
            "weather/weather_30.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_30.png"
            ))),
            "weather/weather_31.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_31.png"
            ))),
            "weather/weather_32.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_32.png"
            ))),
            "weather/weather_33.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_33.png"
            ))),
            "weather/weather_34.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_34.png"
            ))),
            "weather/weather_35.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_35.png"
            ))),
            "weather/weather_36.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_36.png"
            ))),
            "weather/weather_37.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_37.png"
            ))),
            "weather/weather_38.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_38.png"
            ))),
            "weather/weather_39.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_39.png"
            ))),
            "weather/weather_4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_4.png"
            ))),
            "weather/weather_40.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_40.png"
            ))),
            "weather/weather_41.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_41.png"
            ))),
            "weather/weather_42.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_42.png"
            ))),
            "weather/weather_43.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_43.png"
            ))),
            "weather/weather_44.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_44.png"
            ))),
            "weather/weather_5.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_5.png"
            ))),
            "weather/weather_51.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_51.png"
            ))),
            "weather/weather_52.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_52.png"
            ))),
            "weather/weather_53.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_53.png"
            ))),
            "weather/weather_54.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_54.png"
            ))),
            "weather/weather_6.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_6.png"
            ))),
            "weather/weather_7.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_7.png"
            ))),
            "weather/weather_8.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/weather_8.png"
            ))),
            "weather/wind_lvl1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/wind_lvl1.png"
            ))),
            "weather/wind_lvl2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/wind_lvl2.png"
            ))),
            "weather/wind_lvl3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/wind_lvl3.png"
            ))),
            "weather/wind_lvl4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/weather/wind_lvl4.png"
            ))),
            "clock-styles/analog-big/clock_base_day.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-big/clock_base_day.png"
            ))),
            "clock-styles/analog-big/clock_base_night.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-big/clock_base_night.png"
            ))),
            "clock-styles/analog-big/clock_center_dot.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-big/clock_center_dot.png"
            ))),
            "clock-styles/analog-big/clock_hour.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-big/clock_hour.png"
            ))),
            "clock-styles/analog-big/clock_minute.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-big/clock_minute.png"
            ))),
            "clock-styles/analog-big/clock_second.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-big/clock_second.png"
            ))),
            "clock-styles/analog-small/clock_base_day.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/analog-small/clock_base_day.png"
            ))),
            "clock-styles/analog-small/clock_base_night.png" => Some(Cow::Borrowed(
                include_bytes!("../../../assets/clock-styles/analog-small/clock_base_night.png"),
            )),
            "clock-styles/dual/clock_base_day.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_base_day.png"
            ))),
            "clock-styles/dual/clock_base_night.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_base_night.png"
            ))),
            "clock-styles/dual/clock_bg.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_bg.png"
            ))),
            "clock-styles/dual/clock_center_dot.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_center_dot.png"
            ))),
            "clock-styles/dual/clock_hour.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_hour.png"
            ))),
            "clock-styles/dual/clock_minute.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_minute.png"
            ))),
            "clock-styles/dual/clock_second.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/dual/clock_second.png"
            ))),
            "clock-styles/modern_base_default.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/modern_base_default.png"
            ))),
            "clock-styles/modern_forecast_base.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/modern_forecast_base.png"
            ))),
            "clock-styles/sense4/digits/0.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/0.png"
            ))),
            "clock-styles/sense4/digits/1.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/1.png"
            ))),
            "clock-styles/sense4/digits/2.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/2.png"
            ))),
            "clock-styles/sense4/digits/3.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/3.png"
            ))),
            "clock-styles/sense4/digits/4.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/4.png"
            ))),
            "clock-styles/sense4/digits/5.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/5.png"
            ))),
            "clock-styles/sense4/digits/6.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/6.png"
            ))),
            "clock-styles/sense4/digits/7.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/7.png"
            ))),
            "clock-styles/sense4/digits/8.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/8.png"
            ))),
            "clock-styles/sense4/digits/9.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/digits/9.png"
            ))),
            "clock-styles/sense4/weather_bg.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/sense4/weather_bg.png"
            ))),
            "clock-styles/wide_base_default.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/wide_base_default.png"
            ))),
            "clock-styles/wide_forecast_base.png" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/clock-styles/wide_forecast_base.png"
            ))),
            "sounds/sound_clouds.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_clouds.wav"
            ))),
            "sounds/sound_cold.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_cold.wav"
            ))),
            "sounds/sound_fog.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_fog.wav"
            ))),
            "sounds/sound_hot.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_hot.wav"
            ))),
            "sounds/sound_showers.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_showers.wav"
            ))),
            "sounds/sound_snow.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_snow.wav"
            ))),
            "sounds/sound_sunny.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_sunny.wav"
            ))),
            "sounds/sound_thunder.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_thunder.wav"
            ))),
            "sounds/sound_windy.wav" => Some(Cow::Borrowed(include_bytes!(
                "../../../assets/sounds/sound_windy.wav"
            ))),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// 嵌入的 Droid 字型（原版 Clock/Fonts），啟動時註冊到 GPUI text system。
pub fn embedded_fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../../../assets/fonts/DroidSans.ttf")),
        Cow::Borrowed(include_bytes!("../../../assets/fonts/DroidSansMono.ttf")),
    ]
}

/// 尚未實作的 widget 佔位畫面：明說未實作，不以假資料冒充。
pub struct PlaceholderView {
    pub title: SharedString,
    pub detail: SharedString,
}

impl PlaceholderView {
    pub fn new(title: &str, detail: &str) -> Self {
        Self {
            title: title.to_string().into(),
            detail: detail.to_string().into(),
        }
    }
}

impl Render for PlaceholderView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(rgb(0x1a1a1a))
            .text_color(rgb(0xffffff))
            .child(div().text_2xl().child(self.title.clone()))
            .child(div().text_color(rgb(0xaaaaaa)).child(self.detail.clone()))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0x777777))
                    .child("詳見 PARITY.md 的完成狀態清單"),
            )
    }
}
