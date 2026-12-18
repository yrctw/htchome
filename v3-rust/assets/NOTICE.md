# 資源來源與授權

本目錄資源複製自原專案 `../v3`（HTC Home 3.x），未修改原檔：

- `flip/`：`v3/Widgets/Clock/Resources/FlipClock/`（base_default、flip_bg、divider、shadow、am/pm、Digits/0-9）
- `weather/`：`v3/UIFramework/Weather.Resources/Images/`（weather_*.png、cloud_*、wind_lvl*、humidity_lvl* 等）
- `fonts/`：`v3/Widgets/Clock/Fonts/DroidSans.ttf`、`DroidSansMono.ttf`（Droid 字型，Apache License 2.0）
- `icons/`：各 widget 的 `.ico`（clock_icon.ico / icon.ico）
- `sounds/`：`v3/Home.Base/Extras/WeatherSounds/`（9 個天氣音效 wav：clouds/cold/fog/hot/showers/snow/sunny/thunder/windy）
- `logo.png`：`v3/Widgets/Clock/Resources/logo.png`
- `previews/`：`v3/Widgets/Clock/Resources/` 的 8 張樣式預覽圖（`*_preview.png`，Options 樣式選擇用，由 `options.rs` 以 `include_bytes!` 直接嵌入）
- `clock-styles/`：Clock 其他 7 種樣式資源，未修改原檔：
  - `modern_base_default.png`、`modern_forecast_base.png`、`wide_base_default.png`、`wide_forecast_base.png`：`v3/Widgets/Clock/Resources/FlipClock/`
  - `sense4/weather_bg.png`：`v3/Widgets/Clock/Resources/Sense4FlipClock/Background/`；`sense4/digits/`：`v3/Widgets/Clock/Resources/Sense4FlipClock/Digits/`（Sense4 的 am/pm 與 FlipClock 檔案相同，沿用 `flip/am.png`、`flip/pm.png`，未重複複製）
  - `analog-big/`：`v3/Widgets/Clock/Resources/AnalogClockBig/`（底圖 day/night、時/分/秒針、中心點；AnalogClockSmall 的 XAML 亦引用此組指針與中心點）
  - `analog-small/`：`v3/Widgets/Clock/Resources/AnalogClockSmall/` 的底圖 day/night（其指針資源原版 XAML 未引用，未複製）
  - `dual/`：`v3/Widgets/Clock/Resources/DualClock/`（clock_bg、底圖 day/night、時/分/秒針、中心點）

原專案授權為 Apache License 2.0，見專案根目錄 `LICENSE`（複製自 `../LICENSE.md`）。
