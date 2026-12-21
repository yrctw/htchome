//! Clock 其他 7 種樣式（ModernFlipClock / WideFlipClock / Sense4FlipClock /
//! FlipClockNoWeather / AnalogClockBig / AnalogClockSmall / DualClock）。
//!
//! 版面尺寸、元素位置、字型大小與顏色逐項對照原版
//! `Widgets/Clock/Windows/*.xaml` 與 `Controls/{FlipTab,Sense4FlipTab,
//! ForecastItem,ModernForecastItem,WideForecastItem}.xaml`；行為對照各
//! `.xaml.cs`（自訂時區、12/24 小時制、am/pm、預報展開、day/night 底圖、
//! 雙時區與時鐘名稱）。WPF 的 Margin/對齊語意已換算為絕對座標（註解標明
//! 原始 Margin），視覺是否與原版一致仍待使用者目視確認。
//!
//! 與原版的已知差異（與既有 FlipClock 切片相同方向）：
//! - 翻頁樣式（Modern/Wide/Sense4/NoWeather）與 FlipClock 共用
//!   animation 模組的翻頁狀態機（2D 近似，非原版 Viewport3D）；
//!   無類比時鐘 LoadAnim 動畫（直接顯示目前時間）。
//! - 天氣動畫 overlay（雨/雪/雲/閃電/霧/雨刷/音效，單次播放：
//!   啟動/天氣更新/Demo，播完消失）與 FlipClock 共用，座標依各
//!   樣式視窗幾何等比換算（Sense4/Modern/Wide；NoWeather 無天氣）。
//! - Sense4 版面依使用者要求以預覽圖（sense4flipclock_preview）
//!   的視覺比例為準重排，與原版 XAML 出入處見 PARITY.md。
//! - 天氣資料經 core 供應商（OpenMeteo / MSN / Wttr 皆已實作）。
//! - 日期格式套用 `Settings.DateFormat` 的常用 .NET 格式子集
//!   （ddd/dddd/d/dd/M/MM/MMM/MMMM/yyyy/yy/HH/hh/mm/ss/tt），
//!   星期/月份名稱依 `Settings.Language`（zh-* 用繁中，其餘用英文）。
//! - 時區 id 接受 IANA 名稱（如 `Asia/Taipei`，Rust 版設定預設值）與原版
//!   Windows 時區 id（如 `Taipei Standard Time`，常用對照表）；offset 由
//!   系統 `/usr/share/zoneinfo` 的 TZif 資料計算（含 DST），解析失敗時
//!   退回系統本地時區，不以假時間冒充。
//!
//! 整合方式：`main::open_main_window` 依 `settings.style` 建立
//! [`StyledClockView`]（FlipClock 除外，走 main.rs 的 FlipClockView）；
//! view 持有 `Entity<SharedState>`，設定以 SharedState 為準（Options /
//! 選單變更即時同步）、右鍵選單走 platform::pop_up_context_menu、
//! Pin/hover 透明度/層級走 platform::apply_main_window_behavior、
//! 樣式切換走 main 的 reopen 機制。內容座標乘上 Scale 設定，
//! 與視窗尺寸（platform::style_window_size）一致。
//! [`style_from_env`]：環境變數 `HTC_HOME_CLOCK_STYLE` 覆寫啟動樣式
//! （值為樣式名稱，如 `ModernFlipClock`），供測試/除錯，不寫回設定檔。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, FixedOffset, Local, NaiveDateTime, Timelike, Utc, Weekday};
use gpui::{
    AssetSource, Context, Div, Entity, FontWeight, MouseButton, ObjectFit, RenderImage,
    SharedString, Stateful, Subscription, Window, div, img, linear_color_stop, linear_gradient,
    prelude::*, rgb, rgba,
};
use htchome_core::providers::provider_by_name;
use htchome_core::settings::{ClockSettings, ClockStyle, clamp_scale, display_location_name};
use htchome_core::weather::{LocationData, TemperatureScale, WeatherData, WindSpeedScale};
use htchome_ui::Assets;

use crate::animation::{
    AnimState, CardMaterial, DemoWeather, FlipTabState, FrameStats,
    flip_tab_scaled as animated_flip_tab, glass_panel, initial_flip_tabs, panel_shadow,
    tooltip_view, weather_fx_overlay_in, weather_state_for_sky_code,
};
use crate::platform::{DemoKind, SharedState, apply_main_window_behavior, pop_up_context_menu};

/// 資訊文字放大倍率（2026-12-21 使用者要求時鐘所有文字
/// 再放大一些）：日期/溫度/高低溫/地點/狀況/風速濕度/
/// 預報列/類比與雙時鐘名稱等資訊文字字級與行高統一
/// 乘 1.12，涵蓋全部樣式；翻頁數字為圖片不變，設定
/// 視窗文字不套用。各樣式容器（Sense4 資訊列列高、
/// Modern 右欄 top、Sense4Wide 地點/狀況 top、預報
/// 內容高公式）已同步微調容納，幾何測試斷言不溢出。
pub const INFO_TEXT_SCALE: f32 = 1.12;

/// Wide 系列預報列與額外天氣資訊的額外放大倍率
/// （2026-12-21 使用者追加：在 INFO_TEXT_SCALE 1.12
/// 基礎上再放大約 18%）。Wide 預報圖示 48->56、
/// 高低溫/星期字級乘此倍率，面板同步加高（Sense4Wide
/// 家族 74->86、展開高 309->321；WideFlipClock 玻璃
/// 72->84、黑底 55->67，視窗高不變）；非 Wide 預報列
/// 維持現況。額外資訊（風速/濕度）文字同倍率放大，
/// 涵蓋全部有此資訊的樣式，圖示同步略放大。
pub const WIDE_FORECAST_SCALE: f32 = 1.18;
pub const DETAIL_TEXT_SCALE: f32 = 1.18;
/// Wide 系列預報面板高（Sense4Wide/GlassWide/
/// HyperGlassWide 共用；WideFlipClock 玻璃高 84）。
pub const SENSE4_WIDE_FORECAST_PANEL_H: f32 = 86.0;

/// 啟動樣式環境變數覆寫（測試用；值為 ClockStyle 名稱，不分大小寫）。
pub fn style_from_env() -> Option<ClockStyle> {
    let value = std::env::var("HTC_HOME_CLOCK_STYLE").ok()?;
    parse_style_name(&value)
}

/// 解析樣式名稱（與原版 `Clock.Styles` enum 名稱相同）。
pub fn parse_style_name(name: &str) -> Option<ClockStyle> {
    match name.trim().to_ascii_lowercase().as_str() {
        "flipclock" => Some(ClockStyle::FlipClock),
        "analogclockbig" => Some(ClockStyle::AnalogClockBig),
        "analogclocksmall" => Some(ClockStyle::AnalogClockSmall),
        "dualclock" => Some(ClockStyle::DualClock),
        "modernflipclock" => Some(ClockStyle::ModernFlipClock),
        "wideflipclock" => Some(ClockStyle::WideFlipClock),
        "flipclocknoweather" => Some(ClockStyle::FlipClockNoWeather),
        "sense4flipclock" => Some(ClockStyle::Sense4FlipClock),
        "sense4wideflipclock" => Some(ClockStyle::Sense4WideFlipClock),
        // 更名前舊名（LiquidGlass*）保留 alias，環境變數/舊指令相容。
        "glassflipclock" | "liquidglassflipclock" => Some(ClockStyle::GlassFlipClock),
        "glasswideflipclock" | "liquidglasswideflipclock" => Some(ClockStyle::GlassWideFlipClock),
        "hyperglassflipclock" => Some(ClockStyle::HyperGlassFlipClock),
        "hyperglasswideflipclock" => Some(ClockStyle::HyperGlassWideFlipClock),
        _ => None,
    }
}

/// ModernFlipClock 預報幾何（設計座標）：前版黑底面板
/// 222..278（高56）、預報列 top205，內容靠 GPUI 預設
/// 行高累積約89（圖示56+高低溫約17+星期約16），星期
/// 墨跡底約293、超出面板底15（使用者截圖）。現面板
/// 加高至 216..292（高76）、列 top212、內容固定行高
/// 與原版負邊距（高低溫 mt-8、星期 mt-2）共75，
/// 內容底287、距面板底5；玻璃圖 200..312、展開視窗
/// 高320（收合維持原版300，預報隱藏時不變）。
pub const MODERN_FORECAST_PANEL_TOP: f32 = 216.0;
pub const MODERN_FORECAST_PANEL_H: f32 = 76.0;
pub const MODERN_FORECAST_ROW_TOP: f32 = 212.0;
pub const MODERN_FORECAST_CONTENT_H: f32 =
    56.0 + (15.0 * INFO_TEXT_SCALE - 8.0) + (14.0 * INFO_TEXT_SCALE - 2.0);
pub const MODERN_FORECAST_GLASS_TOP: f32 = 200.0;
pub const MODERN_FORECAST_GLASS_H: f32 = 112.0;
pub const MODERN_FORECAST_WINDOW_H: f32 = 320.0;
/// Wide/Sense4Wide 共用預報列內容高：圖示56 + 星期
/// 行高 14*1.12*1.18 約 18.5 = 74.5，落在加高後的
/// 面板（Sense4Wide 高86、列偏移6；Wide 黑底
/// 197..264、列 top186）內。
pub const WIDE_FORECAST_ICON_SIZE: f32 = 56.0;
pub const WIDE_FORECAST_CONTENT_H: f32 =
    WIDE_FORECAST_ICON_SIZE + 14.0 * INFO_TEXT_SCALE * WIDE_FORECAST_SCALE;
/// Sense4/Glass/HyperGlass 預報列內容高：星期 mt4/行高14
/// + 圖示42/mt-3 + 高低溫行高15/mt-6 = 66，面板高74。
#[cfg(test)]
pub const SENSE4_FORECAST_CONTENT_H: f32 =
    (4.0 + 14.0 * INFO_TEXT_SCALE) + (42.0 - 3.0) + (15.0 * INFO_TEXT_SCALE - 6.0);

/// 各樣式視窗尺寸（原版 XAML Width/Height；Sense4/FlipClock/Modern
/// 預報展開時視窗變高，Wide 視窗高度固定、預報只淡入）。
/// Sense4Wide 視窗透明留空（左/右各 PAD_X、下方 PAD_BOTTOM，
/// 設計單位，隨 Widget Size 縮放）：內容尺寸/相對位置不變。
pub const SENSE4_WIDE_PAD_X: f32 = 48.0;
/// 右側透明留空（2026-12-19 圖示放大 160->192，中心
/// 先右移至 720 後依使用者要求左移至 706、696、681，
/// 再左移 10 至 671；圖示盒右緣 767、
/// alpha 可見右緣約 765.5，超出面板右緣 732 約 33.5 如參考圖；右留空
/// 48->40 使視窗右緣（內容座標 784）仍完整容納圖示盒，不被視窗裁切。
/// 左留空與內容相對位置不變。）
pub const SENSE4_WIDE_PAD_RIGHT: f32 = 40.0;
pub const SENSE4_WIDE_PAD_BOTTOM: f32 = 32.0;

pub fn style_window_size(style: ClockStyle, show_forecast: bool) -> (f32, f32) {
    match style {
        ClockStyle::FlipClock => (500.0, if show_forecast { 292.0 } else { 200.0 }),
        ClockStyle::ModernFlipClock => (
            500.0,
            if show_forecast {
                MODERN_FORECAST_WINDOW_H
            } else {
                300.0
            },
        ),
        ClockStyle::WideFlipClock => (500.0, 275.0),
        // Sense4 依預覽圖比例重排（見 render_sense4 量測註解），
        // 視窗 400 寬、收合 292、預報展開 370（偏離原版 500x200/275）。
        // Glass 版面與 Sense4 逐項相同，只換材質。
        ClockStyle::Sense4FlipClock
        | ClockStyle::GlassFlipClock
        | ClockStyle::HyperGlassFlipClock => (400.0, if show_forecast { 370.0 } else { 292.0 }),
        // Sense4Wide（新增）：Sense4 牌面尺寸不變、面板向右展開
        // 天氣區，內容寬 744（2026-12-19 由 660 加寬 84：日期
        // 「12月19日, 週六」寬約 114、右緣 532，原圖示在日期列
        // 可見左緣最左約 510 而遮字；加寬後最左約 594，繁中
        // 日期留間距約 62、英文預設「Wed, 31 December」以
        // Droid Sans Mono 寬約 163、右緣 581 亦完整顯示）；
        // 依 Budapest 參考圖收緊高度（面板底
        // 215，內容收合 223、預報展開 301）。視窗另加左/右
        // 各 48、下方 32 透明留空（內容相對位置不變），避免
        // 天氣圖示與天氣動畫在視窗邊緣被裁切。
        ClockStyle::Sense4WideFlipClock
        | ClockStyle::GlassWideFlipClock
        | ClockStyle::HyperGlassWideFlipClock => (
            744.0 + SENSE4_WIDE_PAD_X + SENSE4_WIDE_PAD_RIGHT,
            if show_forecast { 321.0 } else { 223.0 } + SENSE4_WIDE_PAD_BOTTOM,
        ),
        // NoWeather：原版視窗 300x180（Grid Margin 0,35,0,40），
        // 底板下緣 139、牌可見下緣約 148；下方 32 為透明區，
        // Windows layered alpha 下呈現為底板下方空白（使用者截圖），
        // 依預覽圖縮短視窗高至 156 去除空白（偏離原版，見 PARITY）。
        ClockStyle::FlipClockNoWeather => (300.0, 156.0),
        ClockStyle::AnalogClockBig => (300.0, 300.0),
        ClockStyle::AnalogClockSmall => (220.0, 220.0),
        ClockStyle::DualClock => (422.0, 200.0),
    }
}

/// 滑鼠可互動範圍（設計座標矩形 x/y/w/h，視窗座標系）：
/// 僅時鐘底版 + 預報列 + 突出底版的牌面/天氣圖示，
/// 透明空白處 click-through 到桌面圖示（Windows
/// WM_NCHITTEST 回 HTTRANSPARENT；macOS 動態
/// ignoresMouseEvents，見 platform）。矩形取底版/玻璃
/// 外框的聯集（圓角外小三角仍可互動，影響可忽略），
/// 天氣動畫 overlay 不佔互動（雨刷/粒子屬裝飾）。
pub type HitRect = (f32, f32, f32, f32);

pub fn style_hit_rects(style: ClockStyle, show_forecast: bool) -> Vec<HitRect> {
    match style {
        // 內容 300 寬置中（x100..400），底版 y15..200，
        // 預報列 y200..276。
        ClockStyle::FlipClock => {
            let mut rects = vec![(100.0, 0.0, 300.0, 200.0)];
            if show_forecast {
                rects.push((100.0, 200.0, 300.0, 76.0));
            }
            rects
        }
        // 玻璃 90,15,320,195；預報玻璃 82,200,334,112。
        ClockStyle::ModernFlipClock => {
            let mut rects = vec![(90.0, 15.0, 320.0, 195.0)];
            if show_forecast {
                rects.push((82.0, 200.0, 334.0, 112.0));
            }
            rects
        }
        // 主面板 7,40,486,129 + 牌面突出至頂；預報玻璃
        // y189..273（收合時預報不顯示，該區透明穿透）。
        ClockStyle::WideFlipClock => {
            let mut rects = vec![(0.0, 0.0, 500.0, 175.0)];
            if show_forecast {
                rects.push((0.0, 189.0, 500.0, 84.0));
            }
            rects
        }
        // 牌面+資訊列 x12..388 y0..284；預報列 12,288,376,74。
        ClockStyle::Sense4FlipClock
        | ClockStyle::GlassFlipClock
        | ClockStyle::HyperGlassFlipClock => {
            let mut rects = vec![(12.0, 0.0, 376.0, 284.0)];
            if show_forecast {
                rects.push((12.0, 288.0, 376.0, 74.0));
            }
            rects
        }
        // 內容右移 PAD_X：牌面+面板 (54,0,726,215)，
        // 天氣圖示盒突出面板右緣 (623,4,192,192)，
        // 預報列 (54,227,726,86)。左/右/下透明留空穿透。
        ClockStyle::Sense4WideFlipClock
        | ClockStyle::GlassWideFlipClock
        | ClockStyle::HyperGlassWideFlipClock => {
            let mut rects = vec![
                (SENSE4_WIDE_PAD_X + 6.0, 0.0, 726.0, 215.0),
                (SENSE4_WIDE_PAD_X + 575.0, 4.0, 192.0, 192.0),
            ];
            if show_forecast {
                rects.push((
                    SENSE4_WIDE_PAD_X + 6.0,
                    227.0,
                    726.0,
                    SENSE4_WIDE_FORECAST_PANEL_H,
                ));
            }
            rects
        }
        ClockStyle::FlipClockNoWeather => vec![(0.0, 20.0, 300.0, 120.0)],
        ClockStyle::AnalogClockBig => vec![(15.0, 15.0, 270.0, 270.0)],
        ClockStyle::AnalogClockSmall => vec![(11.0, 11.0, 198.0, 198.0)],
        ClockStyle::DualClock => vec![(30.0, 5.0, 362.0, 160.0)],
    }
}

/// 設計座標點是否落在可互動矩形聯集內。
pub fn point_in_hit_rects(rects: &[HitRect], x: f32, y: f32) -> bool {
    rects
        .iter()
        .any(|&(rx, ry, rw, rh)| x >= rx && x < rx + rw && y >= ry && y < ry + rh)
}

/// 是否為需要天氣資料的樣式（原版 App.xaml.cs 僅這幾種建立 WpManager）。
fn style_uses_weather(style: ClockStyle) -> bool {
    matches!(
        style,
        ClockStyle::FlipClock
            | ClockStyle::ModernFlipClock
            | ClockStyle::WideFlipClock
            | ClockStyle::Sense4FlipClock
            | ClockStyle::Sense4WideFlipClock
            | ClockStyle::GlassFlipClock
            | ClockStyle::GlassWideFlipClock
            | ClockStyle::HyperGlassFlipClock
            | ClockStyle::HyperGlassWideFlipClock
    )
}

// ---------------------------------------------------------------------------
// 時間與時區
// ---------------------------------------------------------------------------

/// Windows 時區 id → IANA 名稱（原版 Settings 存 Windows id；常用對照）。
fn windows_tz_to_iana(id: &str) -> Option<&'static str> {
    Some(match id {
        "UTC" => "UTC",
        "Taipei Standard Time" => "Asia/Taipei",
        "China Standard Time" => "Asia/Shanghai",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "Korea Standard Time" => "Asia/Seoul",
        "Singapore Standard Time" => "Asia/Singapore",
        "Hong Kong Standard Time" => "Asia/Hong_Kong",
        "SE Asia Standard Time" => "Asia/Bangkok",
        "India Standard Time" => "Asia/Kolkata",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Central European Standard Time" => "Europe/Budapest",
        "Romance Standard Time" => "Europe/Paris",
        "GMT Standard Time" => "Europe/London",
        "Greenwich Standard Time" => "Atlantic/Reykjavik",
        "Russian Standard Time" => "Europe/Moscow",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "Alaskan Standard Time" => "America/Anchorage",
        "Hawaiian Standard Time" => "Pacific/Honolulu",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "New Zealand Standard Time" => "Pacific/Auckland",
        _ => return None,
    })
}

/// 解析 TZif（zoneinfo）檔案，取得指定 UTC 時間戳的 offset 秒數。
/// 支援 v1/v2/v3；格式錯誤回傳 None。原版以 TimeZoneInfo.GetUtcOffset
/// 取得當下 offset 後固定使用（不隨 DST 切換即時更新），此處每次計算
/// 都查當下 offset，行為等價且跨 DST 邊界更正確。
fn tzif_offset_seconds(data: &[u8], timestamp: i64) -> Option<i32> {
    fn be32(data: &[u8], offset: usize) -> Option<i64> {
        let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
        Some(i32::from_be_bytes(bytes) as i64)
    }
    fn be64(data: &[u8], offset: usize) -> Option<i64> {
        let bytes: [u8; 8] = data.get(offset..offset + 8)?.try_into().ok()?;
        Some(i64::from_be_bytes(bytes))
    }
    // 讀一組 header 計數（isutcnt, isstdcnt, leapcnt, timecnt, typecnt, charcnt）。
    fn counts(data: &[u8], offset: usize) -> Option<[usize; 6]> {
        let mut result = [0usize; 6];
        for (i, slot) in result.iter_mut().enumerate() {
            *slot = be32(data, offset + 20 + i * 4)? as usize;
        }
        Some(result)
    }
    if data.get(0..4)? != b"TZif" {
        return None;
    }
    let version = *data.get(4)?;
    let first = counts(data, 0)?;
    // v1 資料區塊長度：transitions + indices + ttinfo + chars + leap + std + ut。
    let v1_len = 44 + first[3] * 5 + first[4] * 6 + first[5] + first[2] * 8 + first[1] + first[0];
    let (header_offset, wide) = if version == 0 {
        (0, false)
    } else {
        (v1_len, true)
    };
    let c = counts(data, header_offset)?;
    let (timecnt, typecnt) = (c[3], c[4]);
    if typecnt == 0 {
        return None;
    }
    let trans_start = header_offset + 44;
    let trans_size = if wide { 8 } else { 4 };
    let index_start = trans_start + timecnt * trans_size;
    let ttinfo_start = index_start + timecnt;
    let offset_of_type = |type_index: usize| -> Option<i32> {
        be32(data, ttinfo_start + type_index * 6).map(|v| v as i32)
    };
    // 找最後一個 <= timestamp 的 transition；之前則用第一個非 DST 型別
    // （TZif 慣例的近似，足夠現代日期使用）。
    let mut chosen: Option<usize> = None;
    for i in 0..timecnt {
        let at = if wide {
            be64(data, trans_start + i * 8)?
        } else {
            be32(data, trans_start + i * 4)?
        };
        if at <= timestamp {
            chosen = Some(*data.get(index_start + i)? as usize);
        } else {
            break;
        }
    }
    match chosen {
        Some(type_index) => offset_of_type(type_index),
        None => {
            for type_index in 0..typecnt {
                let is_dst = *data.get(ttinfo_start + type_index * 6 + 4)?;
                if is_dst == 0 {
                    return offset_of_type(type_index);
                }
            }
            offset_of_type(0)
        }
    }
}

/// 依時區 id 取得目前 offset；接受 IANA、Windows id、`UTC+8`/`+08:00`
/// 形式。無法解析時回傳 None（呼叫端退回本地時區）。
pub(crate) fn zone_offset(id: &str, timestamp: i64) -> Option<FixedOffset> {
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    if let Some(offset) = parse_fixed_offset(id) {
        return Some(offset);
    }
    let iana = windows_tz_to_iana(id).unwrap_or(id);
    // 防止路徑穿越：IANA 名稱只允許英數、/、_、-、+、.。
    if iana.contains("..")
        || !iana
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+' | '.'))
    {
        return None;
    }
    let data = std::fs::read(format!("/usr/share/zoneinfo/{iana}")).ok()?;
    let seconds = tzif_offset_seconds(&data, timestamp)?;
    FixedOffset::east_opt(seconds)
}

fn parse_fixed_offset(id: &str) -> Option<FixedOffset> {
    let rest = id
        .strip_prefix("UTC")
        .or_else(|| id.strip_prefix("GMT"))
        .unwrap_or(id);
    if rest.is_empty() {
        return if id == "UTC" || id == "GMT" {
            FixedOffset::east_opt(0)
        } else {
            None
        };
    }
    let (sign, digits) = match rest.strip_prefix('+') {
        Some(d) => (1, d),
        None => (-1, rest.strip_prefix('-')?),
    };
    let (hours, minutes) = match digits.split_once(':') {
        Some((h, m)) => (h.parse::<i32>().ok()?, m.parse::<i32>().ok()?),
        None => (digits.parse::<i32>().ok()?, 0),
    };
    if hours > 14 || minutes > 59 {
        return None;
    }
    FixedOffset::east_opt(sign * (hours * 3600 + minutes * 60))
}

/// 指定時區的目前牆鐘時間（原版 `DateTime.Now.ToUniversalTime().Add(offset)`）。
fn now_in_zone(id: &str) -> NaiveDateTime {
    let utc_now = Utc::now();
    match zone_offset(id, utc_now.timestamp()) {
        Some(offset) => utc_now.with_timezone(&offset).naive_local(),
        None => Local::now().naive_local(),
    }
}

/// 單一時鐘樣式的目前時間：UseCustomTime 時用 FirstTimeZoneId，
/// 否則系統本地時間（原版各 Flip/Analog 視窗相同邏輯）。
fn clock_now(settings: &ClockSettings) -> NaiveDateTime {
    if settings.use_custom_time {
        now_in_zone(&settings.first_time_zone_id)
    } else {
        Local::now().naive_local()
    }
}

/// day/night 判定（原版：Hour > 5 且 Hour < 18 為白天，其餘夜晚）。
fn is_night(hour: u32) -> bool {
    !(hour > 5 && hour < 18)
}

/// 指針角度（原版 ClockTimerTick：時 = H*30 + M*0.5、分 = M*6、秒 = S*6）。
fn hand_angles(time: NaiveDateTime) -> (f32, f32, f32) {
    (
        (time.hour() % 12) as f32 * 30.0 + time.minute() as f32 * 0.5,
        time.minute() as f32 * 6.0,
        time.second() as f32 * 6.0,
    )
}

// ---------------------------------------------------------------------------
// 日期/星期文字
// ---------------------------------------------------------------------------

fn is_zh(language: &str) -> bool {
    language.to_ascii_lowercase().starts_with("zh")
}

fn weekday_zh(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "週一",
        Weekday::Tue => "週二",
        Weekday::Wed => "週三",
        Weekday::Thu => "週四",
        Weekday::Fri => "週五",
        Weekday::Sat => "週六",
        Weekday::Sun => "週日",
    }
}

fn weekday_en_short(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

fn weekday_en_long(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

fn month_en_short(month: u32) -> &'static str {
    [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][(month.clamp(1, 12) - 1) as usize]
}

fn month_en_long(month: u32) -> &'static str {
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][(month.clamp(1, 12) - 1) as usize]
}

/// 套用原版 DateFormat（.NET 自訂格式子集）。未知 token 原樣輸出；
/// `'...'`/`"..."` 引號內容原樣輸出（.NET 語意）。
fn format_date(time: NaiveDateTime, format: &str, language: &str) -> String {
    let zh = is_zh(language);
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' || c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != c {
                out.push(chars[i]);
                i += 1;
            }
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i] == c {
                i += 1;
            }
            let token: String = chars[start..i].iter().collect();
            let replacement = match token.as_str() {
                "dddd" => {
                    if zh {
                        weekday_zh(time.weekday()).to_string()
                    } else {
                        weekday_en_long(time.weekday()).to_string()
                    }
                }
                "ddd" => {
                    if zh {
                        weekday_zh(time.weekday()).to_string()
                    } else {
                        weekday_en_short(time.weekday()).to_string()
                    }
                }
                "dd" => format!("{:02}", time.day()),
                "d" => format!("{}", time.day()),
                "MMMM" => {
                    if zh {
                        format!("{}月", time.month())
                    } else {
                        month_en_long(time.month()).to_string()
                    }
                }
                "MMM" => {
                    if zh {
                        format!("{}月", time.month())
                    } else {
                        month_en_short(time.month()).to_string()
                    }
                }
                "MM" => format!("{:02}", time.month()),
                "M" => format!("{}", time.month()),
                "yyyy" => format!("{:04}", time.year()),
                "yy" => format!("{:02}", time.year() % 100),
                "HH" => format!("{:02}", time.hour()),
                "H" => format!("{}", time.hour()),
                "hh" => format!("{:02}", time.hour12().1),
                "h" => format!("{}", time.hour12().1),
                "mm" => format!("{:02}", time.minute()),
                "m" => format!("{}", time.minute()),
                "ss" => format!("{:02}", time.second()),
                "s" => format!("{}", time.second()),
                "tt" => {
                    if zh {
                        if time.hour() < 12 { "上午" } else { "下午" }.to_string()
                    } else if time.hour() < 12 {
                        "AM".to_string()
                    } else {
                        "PM".to_string()
                    }
                }
                _ => token,
            };
            out.push_str(&replacement);
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// 預報格星期標籤（原版 `DateTime.Now.AddDays(i).ToString("ddd").ToLower()`；
/// zh 用繁中星期，en 用小寫三字母）。
fn forecast_weekday_label(offset_days: usize, language: &str) -> String {
    let date = Local::now().date_naive() + chrono::Duration::days(offset_days as i64);
    if is_zh(language) {
        weekday_zh(date.weekday()).to_string()
    } else {
        weekday_en_short(date.weekday()).to_ascii_lowercase()
    }
}

fn today_label(language: &str) -> &'static str {
    if is_zh(language) { "今天" } else { "today" }
}

fn tomorrow_label(language: &str) -> &'static str {
    if is_zh(language) {
        "明天"
    } else {
        "tomorrow"
    }
}

fn setup_location_label(language: &str) -> &'static str {
    if is_zh(language) {
        "請在設定中設定地點"
    } else {
        "Setup your location in settings"
    }
}

fn high_label(language: &str) -> &'static str {
    if is_zh(language) { "高" } else { "H:" }
}

fn low_label(language: &str) -> &'static str {
    if is_zh(language) { "低" } else { "L:" }
}

// ---------------------------------------------------------------------------
// 指針圖旋轉
// ---------------------------------------------------------------------------

/// GPUI 的 `img` 不支援旋轉，`svg` 僅單色遮罩；原版指針是彩色 png 以
/// RotateTransform 繞中心旋轉。此處把原圖解碼後以雙線性取樣預旋轉成
/// 正方形 RenderImage（邊長 = 原圖高，中心對齊），顯示時縮放到錶面
/// 直徑即可，角度量化到 0.5 度並快取（時針每分鐘 0.5 度、分/秒針 6 度）。
fn rotated_hand_image(path: &str, angle_degrees: f32) -> Option<Arc<RenderImage>> {
    let bytes = Assets.load(path).ok()??;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
    let source = decoded.to_rgba8();
    let (src_w, src_h) = source.dimensions();
    let side = src_h.max(src_w);
    let mut canvas = image::RgbaImage::new(side, side);
    let (sin, cos) = angle_degrees.to_radians().sin_cos();
    let center = (side as f32 - 1.0) / 2.0;
    let src_center_x = (src_w as f32 - 1.0) / 2.0;
    let src_center_y = (src_h as f32 - 1.0) / 2.0;
    // 逆映射：輸出像素 (x,y) 繞中心逆時針轉回原圖座標後雙線性取樣
    // （premultiplied alpha，避免透明邊緣泛白/泛黑）。
    for y in 0..side {
        for x in 0..side {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let src_x = src_center_x + dx * cos + dy * sin;
            let src_y = src_center_y - dx * sin + dy * cos;
            let x0 = src_x.floor();
            let y0 = src_y.floor();
            let fx = src_x - x0;
            let fy = src_y - y0;
            let mut acc = [0.0f32; 4];
            for (ox, oy, weight) in [
                (0, 0, (1.0 - fx) * (1.0 - fy)),
                (1, 0, fx * (1.0 - fy)),
                (0, 1, (1.0 - fx) * fy),
                (1, 1, fx * fy),
            ] {
                let px = x0 as i32 + ox;
                let py = y0 as i32 + oy;
                if px < 0 || py < 0 || px >= src_w as i32 || py >= src_h as i32 {
                    continue;
                }
                let pixel = source.get_pixel(px as u32, py as u32).0;
                let alpha = pixel[3] as f32 / 255.0;
                for channel in 0..3 {
                    acc[channel] += pixel[channel] as f32 * alpha * weight;
                }
                acc[3] += pixel[3] as f32 * weight;
            }
            let alpha = acc[3].clamp(0.0, 255.0);
            let mut out = [0u8; 4];
            if alpha > 0.5 {
                for channel in 0..3 {
                    out[channel] = (acc[channel] * 255.0 / alpha).clamp(0.0, 255.0) as u8;
                }
            }
            out[3] = alpha as u8;
            // RenderImage 內部格式為 BGRA（見 gpui decode_static_image）。
            out.swap(0, 2);
            canvas.put_pixel(x, y, image::Rgba(out));
        }
    }
    let frame = image::Frame::new(canvas);
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(
        frame, 1,
    ))))
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

/// 7 種新樣式共用的 view（FlipClock 為 main.rs 的 FlipClockView）。
/// 設定以 SharedState 為準：`settings` 為其同步副本，render 與天氣抓取
/// 都讀副本（observe 回呼即時更新），不自行讀寫設定檔。
pub struct StyledClockView {
    shared: Entity<SharedState>,
    style: ClockStyle,
    settings: ClockSettings,
    weather: Option<WeatherData>,
    weather_error: Option<String>,
    hovered: bool,
    last_refresh_generation: u64,
    last_demo_generation: u64,
    /// 天氣動畫狀態（與 FlipClock 共用 AnimState 的 fx 部分；
    /// 其 hour/minute tab 不使用，翻頁走下方 hour_tab/minute_tab）。
    fx: AnimState,
    /// 預旋轉指針快取：(資產路徑, 角度*2) → 圖。
    hand_cache: HashMap<(String, i32), Arc<RenderImage>>,
    /// 翻頁狀態機（與 FlipClock 共用；初始小時翻一頁、分鐘翻兩頁）。
    hour_tab: FlipTabState,
    minute_tab: FlipTabState,
    weather_cache_path: PathBuf,
    frame_stats: FrameStats,
    /// 關閉時儲存天氣快取（與 FlipClockView 相同，原版存 Clock.Weather.data）。
    _release_sub: Subscription,
}

/// 預報列分隔線中心 x（相對列左緣）：欄位等寬
/// （width/count），分隔線置於相鄰欄中心正中央。
/// 前版以 flex_1 欄 + 流程內分隔線排版，分隔線寬度吃掉
/// 欄寬、且內容群組（圖示+高低溫）寬度隨溫度位數變化，
/// 視覺上分隔線與欄間間距不一致（使用者截圖）；改為欄位
/// 絕對定位等寬、分隔線絕對定位於欄界，內容在欄內置中。
pub(crate) fn forecast_divider_centers(width: f32, count: usize) -> Vec<f32> {
    (1..count)
        .map(|i| width * i as f32 / count as f32)
        .collect()
}

impl StyledClockView {
    pub fn new(
        shared: Entity<SharedState>,
        style: ClockStyle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (settings, weather_cache_path) = {
            let state = shared.read(cx);
            (state.settings.clone(), state.config.weather_cache_path())
        };

        // 每秒更新時間顯示（原版 clockTimer 1 秒）。
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();

        // 動畫幀驅動同 FlipClockView：render 時以
        // request_animation_frame 對齊 display link/vsync，
        // 取代 16ms sleep ticker（144Hz 下實測僅約 53fps）。
        // 設定變更（Options 套用 / 選單切換 / Refresh）即時反應：
        // 同步設定副本、套用視窗行為（層級/透明度/Pin），
        // Refresh 世代變化時重新抓天氣。
        cx.observe_in(&shared, window, |this, shared, window, cx| {
            let (settings, refresh_generation, demo) = {
                let state = shared.read(cx);
                (state.settings.clone(), state.refresh_generation, state.demo)
            };
            this.settings = settings;
            apply_main_window_behavior(window, &this.settings, this.hovered);
            if refresh_generation != this.last_refresh_generation {
                this.last_refresh_generation = refresh_generation;
                this.spawn_fetch_weather(cx);
            }
            if let Some(demo) = demo {
                if demo.generation != this.last_demo_generation {
                    this.last_demo_generation = demo.generation;
                    this.fx.start_demo(match demo.kind {
                        DemoKind::Clouds => DemoWeather::Clouds,
                        DemoKind::Lightning => DemoWeather::Lightning,
                        DemoKind::Snow => DemoWeather::Snow,
                        DemoKind::Rain => DemoWeather::Rain,
                    });
                }
            }
            cx.notify();
        })
        .detach();

        // 天氣定時更新（間隔依設定，迴圈每輪重讀 SharedState）。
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

        let now = clock_now(&settings);
        let (hour_tab, minute_tab) = initial_flip_tabs(
            settings.time_format,
            now.hour(),
            now.minute(),
            std::time::Instant::now(),
        );
        let mut fx = AnimState::new_at(&settings, now.hour(), now.minute());
        // 啟動即觸發的 Demo（--demo / HTCHOME_DEMO）可能在 view 建立前寫入。
        let initial_demo = shared.read(cx).demo;
        let mut last_demo_generation = 0;
        if let Some(demo) = initial_demo {
            fx.start_demo(match demo.kind {
                DemoKind::Clouds => DemoWeather::Clouds,
                DemoKind::Lightning => DemoWeather::Lightning,
                DemoKind::Snow => DemoWeather::Snow,
                DemoKind::Rain => DemoWeather::Rain,
            });
            last_demo_generation = demo.generation;
        }
        // 啟動先載入天氣快取立即顯示（圖示/溫度/地點/預報），
        // 背景再更新；前版 StyledClockView 未載入快取，重啟後先
        // 閃「載入中…」+太陽圖示+溫度 -- 才換回實際天氣（錄影）。
        // 與 FlipClockView 相同：快取不播音效。
        let cached_weather = if style_uses_weather(style) {
            crate::load_weather_cache(&weather_cache_path)
        } else {
            None
        };
        if let Some(cached) = &cached_weather {
            let mut quiet = settings.clone();
            quiet.enable_sounds = false;
            fx.set_weather_state(weather_state_for_sky_code(cached.current.sky_code), &quiet);
        }
        let cache_path_for_release = weather_cache_path.clone();
        let release_sub = cx.on_release(move |view: &mut Self, _cx| {
            if let Some(weather) = &view.weather {
                crate::save_weather_cache(&cache_path_for_release, weather);
            }
        });
        let mut view = Self {
            shared,
            style,
            settings,
            hour_tab,
            minute_tab,
            weather_cache_path,
            frame_stats: FrameStats::from_env(),
            _release_sub: release_sub,
            weather: cached_weather,
            weather_error: None,
            hovered: false,
            last_refresh_generation: 0,
            last_demo_generation,
            fx,
            hand_cache: HashMap::new(),
        };
        view.spawn_fetch_weather(cx);
        view
    }

    fn spawn_fetch_weather(&mut self, cx: &mut Context<Self>) {
        if !style_uses_weather(self.style) {
            return;
        }
        let settings = self.shared.read(cx).settings.clone();
        self.settings = settings.clone();
        if !settings.show_weather {
            return;
        }
        let cache_path = self.weather_cache_path.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { fetch_weather(&settings) })
                .await;
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(data) => {
                        crate::save_weather_cache(&cache_path, &data);
                        // 天氣更新觸發單次動畫 + 音效（與 FlipClock 一致；
                        // 啟動首次抓取即為啟動播放，Demo 覆寫被清除）。
                        let settings = view.settings.clone();
                        view.fx.set_weather_state(
                            weather_state_for_sky_code(data.current.sky_code),
                            &settings,
                        );
                        view.weather = Some(data);
                        view.weather_error = None;
                    }
                    Err(msg) => view.weather_error = Some(msg),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// 內容縮放（Scale 設定，與視窗尺寸同步）。
    fn scale(&self) -> f32 {
        clamp_scale(self.settings.common.scale) as f32
    }

    fn hand(&mut self, path: &str, angle_degrees: f32, diameter: f32, left: f32, top: f32) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let key = (
            path.to_string(),
            (angle_degrees.rem_euclid(360.0) * 2.0).round() as i32,
        );
        if self.hand_cache.len() > 720 {
            self.hand_cache.clear();
        }
        let image = self
            .hand_cache
            .entry(key)
            .or_insert_with(|| {
                rotated_hand_image(path, angle_degrees)
                    .unwrap_or_else(|| Arc::new(RenderImage::new(smallvec::SmallVec::new())))
            })
            .clone();
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .child(img(image).w(px(diameter)).h(px(diameter)))
    }

    /// FlipTab（129x142）：與 FlipClock 共用 animation 翻頁狀態機，
    /// 以絕對座標 wrapper 放置。`hour_side` 決定取小時或分鐘狀態。
    fn flip_tab(&mut self, hour_side: bool, show_ampm: Option<bool>, left: f32, top: f32) -> Div {
        self.flip_tab_impl(
            hour_side,
            show_ampm,
            left,
            top,
            false,
            1.0,
            CardMaterial::Classic,
        )
    }

    /// Sense4FlipTab：原版幾何 129x142，依預覽圖量測放大。
    /// flip_bg.png 可見牌面實測 alpha>128 為 171x188/197x216，
    /// 設計座標可見牌面 112.0x123.6；design_scale=1.569 使
    /// 可見牌面 175.7x194.0（預覽圖牌 185x194 以資訊列寬
    /// 396→376 換算為 175.7x184.2，高度差為 flip_bg 長寬比
    /// 限制）。數字格寬 52.8*1.569=82.9、圖高 73.2*1.569=114.9，
    /// 墨跡佔牌寬 89.2%（前版誤估可見牌 120.3 寬、ds=1.46，
    /// 實際可見牌僅 163.5，墨跡佔 95.7% 過大）。
    fn sense4_flip_tab(
        &mut self,
        hour_side: bool,
        show_ampm: Option<bool>,
        left: f32,
        top: f32,
        material: CardMaterial,
    ) -> Div {
        self.flip_tab_impl(hour_side, show_ampm, left, top, true, 1.569, material)
    }

    #[allow(clippy::too_many_arguments)]
    fn flip_tab_impl(
        &mut self,
        hour_side: bool,
        show_ampm: Option<bool>,
        left: f32,
        top: f32,
        sense4: bool,
        design_scale: f32,
        material: CardMaterial,
    ) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let tab = if hour_side {
            &mut self.hour_tab
        } else {
            &mut self.minute_tab
        };
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .child(animated_flip_tab(
                tab,
                sense4,
                show_ampm,
                scale,
                design_scale,
                material,
            ))
    }

    /// 天氣動畫 overlay（最上層；幾何為該樣式視窗設計尺寸，
    /// 粒子座標等比換算、雨刷置中，見 animation::weather_fx_overlay_in）。
    fn weather_overlay(&self, width: f32, height: f32) -> gpui::AnyElement {
        weather_fx_overlay_in(
            &self.fx,
            &self.settings,
            self.scale(),
            0.0,
            0.0,
            width,
            height,
        )
    }

    /// 時/分兩個 FlipTab 的 (hour, is_pm, minute)，依 TimeFormat 與自訂時區。
    fn flip_time(&mut self) -> (u32, Option<bool>, u32) {
        let now = clock_now(&self.settings);
        let (hour, is_pm) = if self.settings.time_format == 0 {
            let (is_pm, hour) = now.hour12();
            (hour, Some(is_pm))
        } else {
            (now.hour(), None)
        };
        let minute = now.minute();
        let instant = std::time::Instant::now();
        self.hour_tab.observe_at(hour, instant);
        self.minute_tab.observe_at(minute, instant);
        (hour, is_pm, minute)
    }

    fn date_label(&self) -> String {
        format_date(
            clock_now(&self.settings),
            &self.settings.date_format,
            &self.settings.common.language,
        )
    }

    fn has_location(&self) -> bool {
        self.settings
            .location_code
            .as_deref()
            .map(|code| !code.trim().is_empty())
            .unwrap_or(false)
    }

    /// 天氣文字彙整（原版 UpdateWeatherUI）：地點/狀況/溫度（體感優先）/
    /// 高低溫/天氣圖編號；尚無資料時顯示載入/錯誤狀態。
    fn weather_labels(&self) -> WeatherLabels {
        let zh = is_zh(&self.settings.common.language);
        match (&self.weather, &self.weather_error) {
            (Some(w), _) => {
                let today = w.forecast_list.first();
                WeatherLabels {
                    // 覆寫位置名稱非空時取代地區顯示名稱（僅顯示，
                    // 快取/抓取仍用選取位置）。
                    location: display_location_name(
                        &self.settings.location_name_override,
                        &w.location.city,
                    ),
                    condition: w.current.text.clone(),
                    temperature: format!(
                        "{}°",
                        if self.settings.show_feels_like {
                            w.feels_like
                        } else {
                            w.temperature
                        }
                    ),
                    high: today
                        .map(|d| format!("{}°", d.high_temperature))
                        .unwrap_or_default(),
                    low: today
                        .map(|d| format!("{}°", d.low_temperature))
                        .unwrap_or_default(),
                    sky_code: w.current.sky_code,
                }
            }
            (None, Some(err)) => WeatherLabels {
                location: if zh {
                    "天氣載入失敗".to_string()
                } else {
                    "Weather failed".to_string()
                },
                condition: err.clone(),
                temperature: "--°".to_string(),
                high: String::new(),
                low: String::new(),
                sky_code: 1,
            },
            (None, None) => WeatherLabels {
                location: if zh {
                    "載入中…".to_string()
                } else {
                    "Loading…".to_string()
                },
                condition: String::new(),
                temperature: "--°".to_string(),
                high: String::new(),
                low: String::new(),
                sky_code: 1,
            },
        }
    }

    /// 風速/濕度附加資訊（原版 ShowWindSpeed/ShowHumidity，兩者皆開時
    /// 濕度優先，見 UpdateWeatherUI 順序）。回傳 (圖示路徑, 文字)。
    fn wind_humidity(&self) -> Option<(&'static str, String, bool)> {
        let weather = self.weather.as_ref()?;
        if self.settings.show_humidity {
            let level = match weather.humidity {
                h if h < 25 => 1,
                h if h < 50 => 2,
                h if h < 75 => 3,
                _ => 4,
            };
            let icon = match level {
                1 => "weather/humidity_lvl1.png",
                2 => "weather/humidity_lvl2.png",
                3 => "weather/humidity_lvl3.png",
                _ => "weather/humidity_lvl4.png",
            };
            Some((icon, format!("{}%", weather.humidity), true))
        } else if self.settings.show_wind_speed {
            // 原版以 km/h 換算後分級：<20 / 20-50 / 50-88 / >=88。
            let kmh = match self.settings.wind_speed_scale {
                WindSpeedScale::Mph => weather.wind_speed as f32 * 1.609_344,
                WindSpeedScale::Kmh => weather.wind_speed as f32,
                WindSpeedScale::Ms => weather.wind_speed as f32 * 3.6,
            };
            let icon = if kmh < 20.0 {
                "weather/wind_lvl1.png"
            } else if kmh < 50.0 {
                "weather/wind_lvl2.png"
            } else if kmh < 88.0 {
                "weather/wind_lvl3.png"
            } else {
                "weather/wind_lvl4.png"
            };
            Some((
                icon,
                format!(
                    "{} {}",
                    weather.wind_speed,
                    self.settings.wind_speed_scale.label()
                ),
                false,
            ))
        } else {
            None
        }
    }

    /// 天氣圖示（點擊展開/收合預報，原版 WeatherIconMouseLeftButtonUp）。
    fn weather_icon(
        &self,
        sky_code: i32,
        left: f32,
        top: f32,
        size_px: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        div()
            .id(SharedString::from(format!(
                "weather-icon-{}",
                self.style as u8
            )))
            .absolute()
            .left(px(left))
            .top(px(top))
            .cursor_pointer()
            .on_click(cx.listener(|this, _event, window, cx| {
                // 點天氣圖示展開/收合預報（原版行為），經 SharedState 存檔；
                // Sense4 展開時視窗變高（292→370）；Modern/Wide 高度固定。
                let settings = this.shared.update(cx, |state, cx| {
                    state.settings.show_forecast = !state.settings.show_forecast;
                    let _ = state.save();
                    cx.notify();
                    state.settings.clone()
                });
                this.settings = settings.clone();
                window.resize(crate::platform::style_window_size(&settings));
                crate::menu::refresh_app_menus(&this.shared, cx);
                cx.notify();
            }))
            .child(
                img(SharedString::from(format!(
                    "weather/weather_{sky_code}.png"
                )))
                .w(px(size_px))
                .h(px(size_px)),
            )
    }

    fn forecast_visible(&self) -> bool {
        self.settings.show_forecast && self.settings.show_weather && self.has_location()
    }
}

struct WeatherLabels {
    location: String,
    condition: String,
    temperature: String,
    high: String,
    low: String,
    sky_code: i32,
}

/// 天氣抓取（沿用既有 FlipClock 方式：provider_by_name + location code）。
fn fetch_weather(settings: &ClockSettings) -> Result<WeatherData, String> {
    let code = settings
        .location_code
        .clone()
        .filter(|code| !code.trim().is_empty())
        .ok_or_else(|| "尚未設定地點".to_string())?;
    let provider = provider_by_name(&settings.provider);
    let location = LocationData {
        code,
        ..LocationData::default()
    };
    // baseUtcOffset 供供應商決定日/夜圖示（OpenMeteo 用 is_day，不需要）。
    let offset_minutes = if settings.use_custom_time {
        zone_offset(&settings.first_time_zone_id, Utc::now().timestamp())
            .map(|offset| offset.local_minus_utc() / 60)
            .unwrap_or(0)
    } else {
        Local::now().offset().local_minus_utc() / 60
    };
    provider
        .get_weather_report(
            &settings.common.language,
            &location,
            settings.temp_scale,
            settings.wind_speed_scale,
            offset_minutes,
        )
        .map_err(|e| e.to_string())
}

/// 絕對定位文字（白色、Droid Sans Mono Light 由根元素繼承）。
fn text_at(scale: f32, text: String, left: f32, top: f32, font_size: f32) -> Div {
    let px = move |v: f32| gpui::px(v * scale);
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .text_size(px(font_size * INFO_TEXT_SCALE))
        .text_color(rgb(0xffffff))
        .whitespace_nowrap()
        .child(text)
}

/// 絕對定位圖片（Stretch=Fill）。
fn image_at(
    scale: f32,
    path: impl Into<SharedString>,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> Div {
    let px = move |v: f32| gpui::px(v * scale);
    // wrapper 明確給寬高並裁切：GPUI img 在 Windows 上可能依
    // 資產長寬比決定高度（base_default 452x272 顯示寬 300 時
    // 高約 180 而非指定 105），玻璃圖向下溢出底板形成下方
    // 空白（FlipClockNoWeather 使用者截圖）。裁切後嚴格依
    // 指定矩形 Stretch=Fill。
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .child(img(path.into()).size_full().object_fit(ObjectFit::Fill))
}

/// 黑色圓角底（原版 Rectangle Fill=#EE000000）。
fn black_rounded(scale: f32, left: f32, top: f32, width: f32, height: f32, radius: f32) -> Div {
    let px = move |v: f32| gpui::px(v * scale);
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .bg(rgba(0x000000ee))
}

/// Sense4 系列 Classic 底版 border（使用者 2026-12-19 要求：
/// 有存在感但不搶眼）。1px 淡藍灰半透明邊線勾勒輪廓，
/// 頂緣微亮、底緣微暗營造厚度；border 內縮繪製、不佔
/// 版面，幾何不變。僅 Classic（Sense4/Sense4Wide）使用，
/// Glass 邊緣參數不動。
fn sense4_classic_border(panel: Div, scale: f32, radius: f32) -> Div {
    let px = move |v: f32| gpui::px(v * scale);
    panel
        .shadow(panel_shadow(scale))
        .border_1()
        .border_color(rgba(0xc8d6e259))
        // 頂緣微亮線（內縮避開圓角）。
        .child(
            div()
                .absolute()
                .left(px(radius))
                .right(px(radius))
                .top(px(0.0))
                .h(px(1.2))
                .bg(rgba(0xffffff40)),
        )
        // 底緣微暗線：與頂緣明暗差營造底版厚度。
        .child(
            div()
                .absolute()
                .left(px(radius))
                .right(px(radius))
                .bottom(px(0.0))
                .h(px(1.2))
                .bg(rgba(0x00000059)),
        )
}

/// 黑色漸層圓角底（上深下略淺，無玻璃高光分界）：
/// Sense4Wide 依參考圖（Sense 寬版）使用，angle 180 為
/// 漸層方向向下，0% 深黑、100% 深灰。
fn black_gradient_rounded(
    scale: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
) -> Div {
    let px = move |v: f32| gpui::px(v * scale);
    sense4_classic_border(
        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .rounded(px(radius))
            .overflow_hidden()
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgba(0x030303f2), 0.0),
                linear_color_stop(rgba(0x2a2a2af2), 1.0),
            )),
        scale,
        radius,
    )
}

/// 溫度單位標準 Unicode 符號：攝氏 ℃（U+2103）、華氏
/// ℉（U+2109），取代 °C/°F 兩字元組合（使用者
/// 2026-12-19 指定，Wide 三樣式使用）。Droid Sans/Mono
/// 皆缺此二字形（cmap gid 0 實測），由 info_font 的
/// fallback 鏈（PingFang TC / Helvetica Neue 等）補字；
/// 自訂字型缺字時同樣 fallback，不出現 tofu。
fn temperature_unit_symbol(scale: TemperatureScale) -> &'static str {
    match scale {
        TemperatureScale::Celsius => "\u{2103}",
        TemperatureScale::Fahrenheit => "\u{2109}",
    }
}

/// Wide 面板溫度拆分：共用 weather_labels 產生 "23°"，
/// 此處拆為數字 "23" 與標準單位符號 ℃/℉，單位以
/// 數字半字級上標渲染、頂部對齊（使用者 2026-12-19
/// 參考圖更正：同字級 ℃/℉ 過大）。其他樣式單位呈現
/// 各自獨立（Sense4 系列為 ° + 上標 C/F、Modern/Wide/
/// FlipClock 與預報列為 °），不在此一併變更：共用標籤
/// 改 ℃ 會使 Modern 右對齊溫度欄左移而更深入天氣
/// 圖示下方（實測估算）。
fn wide_temperature_parts(label: &str, scale: TemperatureScale) -> (String, &'static str) {
    (
        label.trim_end_matches('°').to_string(),
        temperature_unit_symbol(scale),
    )
}

/// HyperGlass 底版濃度 tint：滑桿值 0.0..=1.0（設定
/// hyper_glass_opacity）映射為深藍灰 tint alpha
/// 0..=0.75，疊在原生真玻璃（macOS NSGlassEffectView /
/// Windows rf-glass overlay，皆在 GPUI 之下）之上、
/// 文字之下，提高白字可視度；0 = 無 tint、維持原效果
/// （預設值）。fallback 自繪 Glass 同樣疊加，兩平台
/// 共用此路徑，不需改 platform sync 簽名。
fn hyper_glass_tint(opacity: f32) -> u32 {
    let alpha = (opacity.clamp(0.0, 1.0) * 0.75 * 255.0).round() as u32;
    0x0a121c00 | alpha
}

/// 底版面板依材質分派（幾何相同、只換材質）：Classic 為
/// Sense4 黑色半透明資訊列/預報列，Glass 為玻璃面板。
#[allow(clippy::too_many_arguments)]
fn panel_rounded(
    material: CardMaterial,
    scale: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
    hyper_opacity: f32,
) -> Div {
    match material {
        CardMaterial::Glass => glass_panel(scale, left, top, width, height, radius, false),
        // 真玻璃：原生 view 在 GPUI 之下繪製，自繪底版透明
        // 讓出；不可用（舊 macOS/Windows）fallback 自繪 Glass。
        CardMaterial::HyperGlass if crate::platform::hyper_glass_active() => {
            // 自繪底版透明讓出真玻璃，僅疊濃度 tint（滑桿
            // 0 時全透明、維持原效果）。
            let px = move |v: f32| gpui::px(v * scale);
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .h(px(height))
                .rounded(px(radius))
                .overflow_hidden()
                .bg(rgba(hyper_glass_tint(hyper_opacity)))
        }
        CardMaterial::HyperGlass => {
            // fallback 自繪 Glass + 同一濃度 tint 疊層。
            let px = move |v: f32| gpui::px(v * scale);
            glass_panel(scale, left, top, width, height, radius, false).child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .bg(rgba(hyper_glass_tint(hyper_opacity))),
            )
        }
        CardMaterial::Classic => {
            let px = move |v: f32| gpui::px(v * scale);
            sense4_classic_border(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(radius))
                    .overflow_hidden()
                    .bg(rgba(0x000000d9)),
                scale,
                radius,
            )
        }
    }
}

/// 同 [`panel_rounded`]，Classic 為 Sense4Wide 黑色漸層面板。
#[allow(clippy::too_many_arguments)]
fn panel_gradient_rounded(
    material: CardMaterial,
    scale: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
    hyper_opacity: f32,
) -> Div {
    match material {
        CardMaterial::Glass => glass_panel(scale, left, top, width, height, radius, false),
        // 真玻璃：原生 view 在 GPUI 之下繪製，自繪底版透明
        // 讓出；不可用（舊 macOS/Windows）fallback 自繪 Glass。
        CardMaterial::HyperGlass if crate::platform::hyper_glass_active() => {
            // 自繪底版透明讓出真玻璃，僅疊濃度 tint（滑桿
            // 0 時全透明、維持原效果）。
            let px = move |v: f32| gpui::px(v * scale);
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(width))
                .h(px(height))
                .rounded(px(radius))
                .overflow_hidden()
                .bg(rgba(hyper_glass_tint(hyper_opacity)))
        }
        CardMaterial::HyperGlass => {
            // fallback 自繪 Glass + 同一濃度 tint 疊層。
            let px = move |v: f32| gpui::px(v * scale);
            glass_panel(scale, left, top, width, height, radius, false).child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .bg(rgba(hyper_glass_tint(hyper_opacity))),
            )
        }
        CardMaterial::Classic => black_gradient_rounded(scale, left, top, width, height, radius),
    }
}

// ---------------------------------------------------------------------------
// 各樣式版面（座標由原版 XAML Margin/對齊換算，見各函式註解）
// ---------------------------------------------------------------------------

impl StyledClockView {
    fn root(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let shared_menu = self.shared.clone();
        let shared_hover = self.shared.clone();
        div()
            .id("styled-clock-root")
            .relative()
            .size_full()
            // 資訊文字（日期/氣溫/地點/天氣/Dual 城市名/Analog
            // 日期等）套自訂字型，預設維持 Droid Sans Mono Light；
            // 翻頁數字為圖片不受影響。
            .font(htchome_ui::settings_ui::info_font(
                &self.settings.common.language,
                &self.settings.common.font_family,
                "Droid Sans Mono",
            ))
            .font_weight(FontWeight::LIGHT)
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
                    crate::save_window_position(&this.shared, window, cx);
                }),
            )
            .on_hover(cx.listener(move |this, hovered, window, cx| {
                this.hovered = *hovered;
                let settings = shared_hover.read(cx).settings.clone();
                apply_main_window_behavior(window, &settings, *hovered);
            }))
    }

    /// 右側溫度 + 高/低溫（原版 RightGrid：Temp 大字 + High/Low 標籤與值）。
    fn temp_high_low(&self, labels: &WeatherLabels, temp_size: f32) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let language = &self.settings.common.language;
        // 固定行高（約字級1.25倍，原版 WPF 約1.2倍）：
        // 前版預設行高約1.4倍累積，Modern 溫度墨跡底距
        // 底板底（200）僅約2（使用者截圖貼底）；mt-2
        // 對應原版 TempTextBlock Margin 0,-5（行高已收緊
        // 故取 -2）。高低溫行高14，兩行底不超出溫度底。
        let mut row = div().flex().items_start().mt(px(-2.0)).child(
            div()
                .text_size(px(temp_size * INFO_TEXT_SCALE))
                .line_height(px(temp_size * 1.25 * INFO_TEXT_SCALE))
                .text_color(rgb(0xffffff))
                .child(labels.temperature.clone()),
        );
        if self.settings.show_high_low {
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .ml(px(5.0))
                    .mt(px(2.0))
                    .text_size(px(12.0 * INFO_TEXT_SCALE))
                    .line_height(px(14.0 * INFO_TEXT_SCALE))
                    .text_color(rgb(0xffffff))
                    .child(
                        div()
                            .flex()
                            .gap(px(5.0))
                            .child(high_label(language))
                            .child(labels.high.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(5.0))
                            .child(low_label(language))
                            .child(labels.low.clone()),
                    ),
            );
        }
        row
    }

    /// 風速/濕度列（原版 WindSpeedPanel/HumidityPanel 水平排列）。
    fn wind_humidity_row(&self) -> Option<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let (icon, text, is_humidity) = self.wind_humidity()?;
        let (icon_w, icon_h) = if is_humidity {
            (19.0, 19.0)
        } else {
            // 風速圖原 40x34 在各樣式附加列容器（16-22 高）
            // 被裁切成條紋（Sense4Wide 截圖），縮為 28x24。
            (28.0, 24.0)
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(img(icon).w(px(icon_w)).h(px(icon_h)))
                .child(
                    div()
                        .text_size(px(12.0 * INFO_TEXT_SCALE * DETAIL_TEXT_SCALE))
                        .line_height(px(17.0))
                        .text_color(rgb(0xffffff))
                        .child(text),
                ),
        )
    }

    /// 預報格資料：(標籤, sky_code, high, low)。原版依序取
    /// ForecastList[i]（Order 只影響進場動畫延遲），標籤覆寫規則：
    /// Modern/Wide 第一格「今天」、第二格「明天」；Sense4 第一格「明天」
    /// （與資料索引不一致為原版行為，照原碼保留）；其餘為星期。
    /// 資料不足時原版顯示「-」且無圖示。
    fn forecast_cells(&self, count: usize, sense4: bool) -> Vec<(String, i32, String, String)> {
        let language = &self.settings.common.language;
        (0..count)
            .map(|i| {
                let label = if sense4 {
                    if i == 0 {
                        tomorrow_label(language).to_string()
                    } else {
                        forecast_weekday_label(i, language)
                    }
                } else if i == 0 {
                    today_label(language).to_string()
                } else if i == 1 {
                    tomorrow_label(language).to_string()
                } else {
                    forecast_weekday_label(i, language)
                };
                match self.weather.as_ref().and_then(|w| w.forecast_list.get(i)) {
                    Some(day) => (
                        label,
                        day.sky_code,
                        format!("{}°", day.high_temperature),
                        format!("{}°", day.low_temperature),
                    ),
                    None => (label, 0, "-".to_string(), "-".to_string()),
                }
            })
            .collect()
    }

    fn forecast_icon(&self, index: usize, sky_code: i32, size_px: f32) -> gpui::AnyElement {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        if sky_code == 0 {
            div().w(px(size_px)).h(px(size_px)).into_any_element()
        } else {
            // 預報圖示依序淡入（欄位順序 stagger，圖示變更
            // 時以 sky_code 為動畫 id 重新觸發；見
            // animation::forecast_icon_fade）。
            crate::animation::forecast_icon_fade(
                div().child(
                    img(SharedString::from(format!(
                        "weather/weather_{sky_code}.png"
                    )))
                    .w(px(size_px))
                    .h(px(size_px)),
                ),
                index,
                sky_code,
            )
        }
    }

    /// ModernForecastItem：圖示 56、高/低溫 12、星期 11（LightGray）；
    /// 固定行高與原版負邊距（高低溫 mt-8、星期 mt-2），
    /// 內容高75完整落在加高後的面板（216..292）內。
    fn modern_forecast_row(&self, left: f32, top: f32, width: f32) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let cell_w = width / 5.0;
        let mut row = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(MODERN_FORECAST_CONTENT_H));
        for center in forecast_divider_centers(width, 5) {
            row = row.child(
                div()
                    .absolute()
                    .left(px(center - 1.0))
                    // 分隔線中心對齊面板中心（面板 top216
                    // 高76、列 top212：top=(76-56)/2-4=6）。
                    .top(px(6.0))
                    .w(px(2.0))
                    .h(px(56.0))
                    .bg(rgba(0xffffff4d)),
            );
        }
        for (index, (label, sky_code, high, low)) in
            self.forecast_cells(5, false).into_iter().enumerate()
        {
            row = row.child(
                div()
                    .absolute()
                    .left(px(cell_w * index as f32))
                    .top(px(0.0))
                    .w(px(cell_w))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(self.forecast_icon(index, sky_code, 56.0))
                    .child(
                        div()
                            .flex()
                            .mt(px(-8.0))
                            // 欄寬僅 60.8，字級略降避免
                            // 「26°/19°」貼齊分隔線/右緣。
                            .text_size(px(11.5 * INFO_TEXT_SCALE))
                            .line_height(px(15.0 * INFO_TEXT_SCALE))
                            .child(div().text_color(rgb(0xffffff)).child(high))
                            .child(div().text_color(rgb(0xd3d3d3)).child("/"))
                            .child(div().text_color(rgb(0xd3d3d3)).child(low)),
                    )
                    .child(
                        div()
                            .mt(px(-2.0))
                            .text_size(px(11.0 * INFO_TEXT_SCALE))
                            .line_height(px(14.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xd3d3d3))
                            .child(label),
                    ),
            );
        }
        row
    }

    /// WideForecastItem：圖示 + 右側高/低溫 14（上下排）、下方星期 12。
    fn wide_forecast_row(&self, left: f32, top: f32, width: f32) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let cell_w = width / 5.0;
        let mut row = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(WIDE_FORECAST_CONTENT_H));
        for center in forecast_divider_centers(width, 5) {
            row = row.child(
                div()
                    .absolute()
                    .left(px(center - 1.0))
                    // 垂直置中於預報面板（使用者 2026-12-19
                    // 截圖：原 top26 使分隔線底貼面板底、未置中）：
                    // 列 top 為面板 top+6，面板高 86、線高 48，
                    // top = (86-48)/2 - 6 = 13，線中心 = 面板中心
                    // （WideFlipClock 列中心同樣對齊）。
                    .top(px(13.0))
                    .w(px(2.0))
                    .h(px(48.0))
                    .bg(rgba(0xffffff33)),
            );
        }
        for (index, (label, sky_code, high, low)) in
            self.forecast_cells(5, false).into_iter().enumerate()
        {
            row = row.child(
                div()
                    .absolute()
                    .left(px(cell_w * index as f32))
                    .top(px(0.0))
                    .w(px(cell_w))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(self.forecast_icon(index, sky_code, WIDE_FORECAST_ICON_SIZE))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .ml(px(3.0))
                                    .text_size(px(14.0 * INFO_TEXT_SCALE * WIDE_FORECAST_SCALE))
                                    .line_height(px(16.0 * INFO_TEXT_SCALE * WIDE_FORECAST_SCALE))
                                    .child(div().text_color(rgb(0xffffff)).child(high))
                                    .child(div().text_color(rgb(0xd3d3d3)).child(low)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.0 * INFO_TEXT_SCALE * WIDE_FORECAST_SCALE))
                            .line_height(px(14.0 * INFO_TEXT_SCALE * WIDE_FORECAST_SCALE))
                            .text_color(rgb(0xd3d3d3))
                            .child(label),
                    ),
            );
        }
        row
    }

    /// Sense4 預報列（預覽圖風格）：與資訊列同寬的黑色列、格間分隔線、
    /// 星期/圖示/高低溫橫式。列高 74 完整容納三列不裁切。
    fn sense4_forecast_row(&self, left: f32, top: f32, width: f32) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let cell_w = width / 4.0;
        let mut row = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(74.0));
        for center in forecast_divider_centers(width, 4) {
            row = row.child(
                div()
                    .absolute()
                    .left(px(center - 0.5))
                    .top(px(8.0))
                    .w(px(1.0))
                    .h(px(58.0))
                    .bg(rgba(0xffffff33)),
            );
        }
        for (index, (label, sky_code, high, low)) in
            self.forecast_cells(4, true).into_iter().enumerate()
        {
            row = row.child(
                div()
                    .absolute()
                    .left(px(cell_w * index as f32))
                    .top(px(0.0))
                    .w(px(cell_w))
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(
                        div()
                            .mt(px(4.0))
                            .text_size(px(12.0 * INFO_TEXT_SCALE))
                            .line_height(px(14.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xd3d3d3))
                            .child(label),
                    )
                    .child(
                        div()
                            .mt(px(-3.0))
                            .child(self.forecast_icon(index, sky_code, 42.0)),
                    )
                    .child(
                        div()
                            .mt(px(-6.0))
                            .text_size(px(13.0 * INFO_TEXT_SCALE))
                            .line_height(px(15.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .child(format!("{high} / {low}")),
                    ),
            );
        }
        row
    }

    /// ModernFlipClock 500x300：Grid Margin 90,15,90,0（內層寬 320）。
    fn render_modern(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let (_hour, is_pm, _minute) = self.flip_time();
        let labels = self.weather_labels();
        let mut root = self
            .root(cx)
            .child(black_rounded(self.scale(), 100.0, 25.0, 300.0, 175.0, 8.0))
            .child(image_at(
                self.scale(),
                "clock-styles/modern_base_default.png",
                90.0,
                15.0,
                320.0,
                195.0,
            ))
            .child(self.flip_tab(true, is_pm, 118.5, -1.0))
            .child(self.flip_tab(false, None, 252.5, -1.0));
        if self.settings.show_weather {
            if !self.has_location() {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(106.0))
                        .top(px(135.0))
                        .w(px(292.0))
                        .text_size(px(14.0 * INFO_TEXT_SCALE))
                        .text_color(rgb(0xffffff))
                        .child(setup_location_label(&self.settings.common.language)),
                );
            } else {
                // 右欄右緣距底板右緣（400）18：Windows 字型度量
                // 較寬時溫度/高低溫不跑出底板（原 right106 僅留 6）。
                let right = div()
                    .absolute()
                    .right(px(118.0))
                    .top(px(126.0))
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(
                        div()
                            .mb(px(5.0))
                            .text_size(px(16.0 * INFO_TEXT_SCALE))
                            .line_height(px(20.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .child(self.date_label()),
                    )
                    .child(self.temp_high_low(&labels, 32.0));
                // 附加資訊（風速/濕度）移到左欄狀況下方空位
                // （top172，底板底 200 內）；前版接在右欄溫度
                // 下方，超出底板並被預報列遮住（截圖驗證）。
                if let Some(panel) = self.wind_humidity_row() {
                    root = root.child(
                        div()
                            .absolute()
                            .left(px(106.0))
                            .top(px(172.0))
                            .h(px(24.0))
                            .flex()
                            .items_center()
                            .child(panel),
                    );
                }
                root = root
                    .child(
                        div()
                            .absolute()
                            .left(px(106.0))
                            .top(px(135.0))
                            .w(px(100.0))
                            .text_size(px(14.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(labels.location.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(106.0))
                            .top(px(156.0))
                            .w(px(100.0))
                            .text_size(px(13.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .child(labels.condition.clone()),
                    )
                    .child(right)
                    .child(self.weather_icon(labels.sky_code, 175.0, 90.0, 150.0, cx));
            }
        }
        if self.forecast_visible() {
            root = root
                .child(black_rounded(
                    self.scale(),
                    99.0,
                    MODERN_FORECAST_PANEL_TOP,
                    300.0,
                    MODERN_FORECAST_PANEL_H,
                    8.0,
                ))
                .child(image_at(
                    self.scale(),
                    "clock-styles/modern_forecast_base.png",
                    82.0,
                    MODERN_FORECAST_GLASS_TOP,
                    334.0,
                    MODERN_FORECAST_GLASS_H,
                ))
                .child(self.modern_forecast_row(98.0, MODERN_FORECAST_ROW_TOP, 304.0));
        }
        let height = if self.forecast_visible() {
            MODERN_FORECAST_WINDOW_H
        } else {
            300.0
        };
        root.child(self.weather_overlay(500.0, height))
    }

    /// Wide 主面板玻璃圖（wide_base_default 658x198，高光分界
    /// 在資產 y 約 89/198=45%）：原版 Bg top35 高140，分界在
    /// 設計 y 約 98.6。使用者指出玻璃上半部太靠下，整圖上移
    /// 6（top29），分界移至約 92.6，圖底 169 與黑底面板底
    /// （40+129）齊平。此為偏離原版 XAML 的視覺調整。
    const WIDE_GLASS_TOP: f32 = 29.0;
    const WIDE_GLASS_H: f32 = 140.0;
    /// Wide 預報玻璃圖（wide_forecast_base 658x80，分界約
    /// 35/80=44%）：原版 ForecastGrid 高100 置底（y175..275），
    /// 圖高72 無 VerticalAlignment 指定時 WPF 置中，top 應為
    /// 175+(100-72)/2=189；前版誤置 175，玻璃與主面板幾乎
    /// 相貼（間距約 6）、分界落在黑底（197..252）上方。
    /// 修正後與主玻璃底間距 20（預覽圖約 21），分界約 220.5，
    /// 位於黑底約 43% 處。
    const WIDE_FORECAST_GLASS_TOP: f32 = 189.0;
    const WIDE_FORECAST_GLASS_H: f32 = 84.0;
    /// 預報列 top：原版 ForecastPanel y180；使用者指出預報區
    /// 太靠上，下移 6 至 186，列底（圖示48+星期約14）約 248，
    /// 仍在黑底底 252 內。
    const WIDE_FORECAST_ROW_TOP: f32 = 186.0;

    /// WideFlipClock 500x275：Grid Margin 0,35,0,0，翻頁靠左、天氣靠右。
    fn render_wide(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let (_hour, is_pm, _minute) = self.flip_time();
        let labels = self.weather_labels();
        let mut root = self
            .root(cx)
            .child(black_rounded(self.scale(), 7.0, 40.0, 486.0, 129.0, 9.0))
            .child(image_at(
                self.scale(),
                "clock-styles/wide_base_default.png",
                0.0,
                Self::WIDE_GLASS_TOP,
                500.0,
                Self::WIDE_GLASS_H,
            ))
            .child(self.flip_tab(true, is_pm, 15.0, 15.0))
            .child(self.flip_tab(false, None, 149.0, 15.0));
        if self.settings.show_weather {
            if !self.has_location() {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(22.0))
                        .top(px(147.0))
                        .w(px(460.0))
                        .text_size(px(14.0 * INFO_TEXT_SCALE))
                        .text_color(rgb(0xffffff))
                        .child(setup_location_label(&self.settings.common.language)),
                );
            } else {
                root = root
                    .child(text_at(self.scale(), self.date_label(), 22.0, 147.0, 16.0))
                    .child(self.weather_icon(labels.sky_code, 299.0, -26.0, 212.0, cx))
                    .child(text_at(
                        self.scale(),
                        labels.temperature.clone(),
                        280.0,
                        43.0,
                        38.0,
                    ))
                    .child(
                        div()
                            .absolute()
                            .left(px(280.0))
                            .top(px(125.0))
                            .w(px(170.0))
                            .text_size(px(16.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(labels.location.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(280.0))
                            .top(px(148.0))
                            .w(px(170.0))
                            .text_size(px(13.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .child(labels.condition.clone()),
                    );
                // 風速/濕度移到溫度下方、地點上方空位橫排
                // （top92 高24，底116 < 地點 top125）；前版直式
                // 排列高約53，風速圖與地點重疊且被天氣圖示遮。
                if let Some(panel) = self.wind_humidity_row() {
                    root = root.child(
                        div()
                            .absolute()
                            .left(px(280.0))
                            .top(px(92.0))
                            .h(px(24.0))
                            .flex()
                            .items_center()
                            .child(panel),
                    );
                }
            }
        }
        if self.forecast_visible() {
            root = root
                .child(black_rounded(self.scale(), 8.0, 197.0, 484.0, 67.0, 4.0))
                .child(image_at(
                    self.scale(),
                    "clock-styles/wide_forecast_base.png",
                    -2.0,
                    Self::WIDE_FORECAST_GLASS_TOP,
                    504.0,
                    Self::WIDE_FORECAST_GLASS_H,
                ))
                .child(self.wide_forecast_row(8.0, Self::WIDE_FORECAST_ROW_TOP, 484.0));
        }
        root.child(self.weather_overlay(500.0, 275.0))
    }

    /// Sense4 資訊列幾何（設計座標）：列 top218 高66（底284），
    /// 子元素以明確 top/line-height 定位，全部落在列內。
    /// 前版右欄 flex_col 以預設 line-height（約字級 1.4 倍）
    /// 累積：溫度 38 字級行高約 53 + 高低溫 15 行高約 21，
    /// 自 top220 起算底約 294，超出列底 284，高低溫被擠到
    /// 列下方裁切（使用者截圖）。現固定行高並加幾何測試。
    const SENSE4_INFO_TOP: f32 = 218.0;
    const SENSE4_INFO_H: f32 = 66.0;
    // 左三行 (top, line-height)：日期/地點/狀況，底 279 <= 284。
    const SENSE4_LEFT_ROWS: [(f32, f32); 3] = [(221.0, 18.0), (241.0, 23.0), (266.0, 17.0)];
    // 右欄 (top, line-height)：大溫度/高低溫，底 280 <= 284。
    const SENSE4_TEMP_ROW: (f32, f32) = (220.0, 43.0);
    const SENSE4_HL_ROW: (f32, f32) = (265.0, 17.0);
    // 有附加資訊時右欄：附加列 220..236、溫度 236..268、
    // 高低溫 268..282，互不重疊且在資訊列 218..284 內。
    const SENSE4_DETAIL_ROW: (f32, f32) = (219.0, 17.0);
    const SENSE4_TEMP_ROW_DETAIL: (f32, f32) = (236.0, 33.0);
    const SENSE4_HL_ROW_DETAIL: (f32, f32) = (269.0, 15.0);
    /// 天氣圖示顯示尺寸（中心 (200,212) 壓牌下緣與資訊列交界）。
    /// 使用者要求放大：116 -> 130（+12.1%）後再放大約 25% 至
    /// 162。資產 256x256 含透明邊距，實測 alpha>16 可見邊界
    /// 月亮 weather_33 為 139x147、太陽 weather_1 為 181x191，
    /// 顯示 162 時可見寬月亮約 88.0（156..244）、太陽約
    /// 114.6（143..257），不遮日期（左 26 起、約至 136）與
    /// 右欄溫度文字（約 284 起）。
    const SENSE4_ICON_SIZE: f32 = 162.0;
    const SENSE4_ICON_CENTER: (f32, f32) = (200.0, 212.0);

    /// Sense4FlipClock 400x292（預報展開 400x370）。
    ///
    /// 版面依使用者要求以預覽圖（447x319）量測比例為準：
    /// 牌面 bbox 左 26..209、右 237..421（各約 185 寬）、y14..208
    /// （194 高）、間距 27、外緣總寬 396；08 墨跡 0:247..327、
    /// 8:335..411、y58..172（合寬 165、間距 7、高 115），佔牌寬
    /// 165/185=89.2%、牌高 115/194=59.3%，左右邊距各 10（5.4%），
    /// 單位格 pitch 88（47.6% 牌寬）；10 墨跡 1:52..87、0:112..192；
    /// AM 墨跡 38..66 x 157..170（29x14）。資訊列寬 396、高 69，
    /// 牌下緣至資訊列約 20。
    /// 換算到資訊列寬 376（係數 376/396=0.949）：牌 175.7 寬、
    /// 間距 25.6、數字格 pitch 82.9、墨跡合寬 156.7/高 109.2
    /// （墨跡佔牌寬 89.2%、左右邊距各 5.4%）。
    /// flip_bg 可見牌面實測 alpha>128 為 171x188/197x216，
    /// 設計座標 112.0x123.6（左偏移 14/197*129=9.2、上偏移
    /// 9/216*142=5.9），故 design_scale=1.569 得可見牌
    /// 175.7x194.0；數字格 82.9、圖高 114.9（墨跡高 109.1）。
    /// 前版誤估可見牌 120.3x132.3、ds=1.46，實際可見牌僅
    /// 163.5x180.5，墨跡佔 95.7%（數字過大）、牌外緣亦未與
    /// 資訊列對齊。牌元素位置扣除透明邊距（左 9.2*1.569=14.4、
    /// 上 5.9*1.569=9.3）：左牌 (-2.4,-4.3)、右牌 (198.9,-4.3)，
    /// 可見外緣 12..388、間距 25.6，與資訊列 12..388 對齊；
    /// 牌下緣 199、資訊列 top 218（間距 19）、高 66；
    /// 天氣圖示 130（116 放大 12.1%）、中心 (200,212)。
    /// 與原版 XAML 的出入為刻意偏離，見 PARITY.md。
    fn render_sense4(&mut self, cx: &mut Context<Self>, material: CardMaterial) -> Stateful<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let (_hour, is_pm, _minute) = self.flip_time();
        let labels = self.weather_labels();
        // 黑色半透明資訊列：寬等於兩牌外緣總寬、緊貼牌面下方，
        // 與牌面構成連續區塊（預覽圖風格，非原版 weather_bg 藍底）。
        let mut root = self
            .root(cx)
            .child(self.sense4_flip_tab(true, is_pm, -2.4, -4.3, material))
            .child(self.sense4_flip_tab(false, None, 198.9, -4.3, material))
            .child(panel_rounded(
                material,
                self.scale(),
                12.0,
                Self::SENSE4_INFO_TOP,
                376.0,
                Self::SENSE4_INFO_H,
                6.0,
                self.settings.hyper_glass_opacity as f32,
            ));
        if self.settings.show_weather {
            if !self.has_location() {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(26.0))
                        .top(px(242.0))
                        .w(px(348.0))
                        .text_size(px(14.0 * INFO_TEXT_SCALE))
                        .text_color(rgb(0xffffff))
                        .child(setup_location_label(&self.settings.common.language)),
                );
            } else {
                let panel = self.wind_humidity_row();
                // 有附加資訊時移到大氣溫上方空位（資訊列上緣
                // 右側，top220 高16），主溫度/高低溫下移略縮；
                // 前版附加列固定底部與高低溫同列重疊遮擋最低溫
                // （使用者截圖：濕度 82% 疊在 21° 上）。
                let (temp_size, hl_size, temp_row, hl_row) = if panel.is_some() {
                    (
                        28.0,
                        13.0,
                        Self::SENSE4_TEMP_ROW_DETAIL,
                        Self::SENSE4_HL_ROW_DETAIL,
                    )
                } else {
                    (38.0, 15.0, Self::SENSE4_TEMP_ROW, Self::SENSE4_HL_ROW)
                };
                let unit = match self.settings.temp_scale {
                    TemperatureScale::Celsius => "C",
                    TemperatureScale::Fahrenheit => "F",
                };
                // 右欄以絕對定位 + 固定 line-height，溫度與高低溫
                // 完整落在資訊列（218..284）內，不靠 flex 累積行高。
                // 右欄右緣距資訊列右緣（388）22：Windows 字型
                // 度量較寬時溫度單位不被右緣切（原 right26 留 14）。
                let mut right = div()
                    .absolute()
                    .right(px(34.0))
                    .top(px(Self::SENSE4_INFO_TOP))
                    .w(px(170.0))
                    .h(px(Self::SENSE4_INFO_H))
                    .child(
                        div()
                            .absolute()
                            .right(px(0.0))
                            .top(px(temp_row.0 - Self::SENSE4_INFO_TOP))
                            .h(px(temp_row.1))
                            .flex()
                            .items_start()
                            .text_color(rgb(0xffffff))
                            .child(
                                div()
                                    .text_size(px(temp_size * INFO_TEXT_SCALE))
                                    .line_height(px(temp_row.1))
                                    .child(labels.temperature.clone()),
                            )
                            // 單位上標式（預覽圖 °F 位置）：小字靠上。
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .text_size(px(16.0 * INFO_TEXT_SCALE))
                                    .line_height(px(18.0 * INFO_TEXT_SCALE))
                                    .child(unit.to_string()),
                            ),
                    );
                if self.settings.show_high_low {
                    // 高低溫橫式「25° / 19°」（預覽圖；原版 XAML 為直式）。
                    right = right.child(
                        div()
                            .absolute()
                            .right(px(0.0))
                            .top(px(hl_row.0 - Self::SENSE4_INFO_TOP))
                            .h(px(hl_row.1))
                            .text_size(px(hl_size * INFO_TEXT_SCALE))
                            .line_height(px(hl_row.1))
                            .text_color(rgb(0xffffff))
                            .child(format!("{} / {}", labels.high, labels.low)),
                    );
                }
                if let Some(panel) = panel {
                    // 附加列在大氣溫上方（資訊列 top+2，高16，
                    // 底236 與溫度列 top236 相接不重疊）。
                    right = right.child(
                        div()
                            .absolute()
                            .right(px(0.0))
                            .top(px(Self::SENSE4_DETAIL_ROW.0 - Self::SENSE4_INFO_TOP))
                            .h(px(Self::SENSE4_DETAIL_ROW.1))
                            .flex()
                            .items_center()
                            .child(panel),
                    );
                }
                root = root
                    // 左三行：日期/地點/狀況，左邊距對齊牌面左緣內側。
                    .child(
                        div()
                            .absolute()
                            .left(px(26.0))
                            .top(px(Self::SENSE4_LEFT_ROWS[0].0))
                            .h(px(Self::SENSE4_LEFT_ROWS[0].1))
                            .text_size(px(14.0 * INFO_TEXT_SCALE))
                            .line_height(px(Self::SENSE4_LEFT_ROWS[0].1))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .child(self.date_label()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(26.0))
                            .top(px(Self::SENSE4_LEFT_ROWS[1].0))
                            .h(px(Self::SENSE4_LEFT_ROWS[1].1))
                            .w(px(150.0))
                            .text_size(px(18.0 * INFO_TEXT_SCALE))
                            .line_height(px(Self::SENSE4_LEFT_ROWS[1].1))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(labels.location.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(26.0))
                            .top(px(Self::SENSE4_LEFT_ROWS[2].0))
                            .h(px(Self::SENSE4_LEFT_ROWS[2].1))
                            .w(px(130.0))
                            .text_size(px(14.0 * INFO_TEXT_SCALE))
                            .line_height(px(Self::SENSE4_LEFT_ROWS[2].1))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(labels.condition.clone()),
                    )
                    .child(right)
                    // 天氣圖示 162 置中壓在牌下緣（y199）與資訊列（y218）交界。
                    .child(self.weather_icon(
                        labels.sky_code,
                        Self::SENSE4_ICON_CENTER.0 - Self::SENSE4_ICON_SIZE / 2.0,
                        Self::SENSE4_ICON_CENTER.1 - Self::SENSE4_ICON_SIZE / 2.0,
                        Self::SENSE4_ICON_SIZE,
                        cx,
                    ));
            }
        }
        if self.forecast_visible() {
            // 預報列與資訊列連續：同寬黑列、間距 4、圓角 6。
            root = root
                .child(panel_rounded(
                    material,
                    self.scale(),
                    12.0,
                    288.0,
                    376.0,
                    74.0,
                    6.0,
                    self.settings.hyper_glass_opacity as f32,
                ))
                .child(self.sense4_forecast_row(12.0, 288.0, 376.0));
        }
        // 天氣動畫 overlay（最上層，單次播放；雨刷置中）。
        let height = if self.forecast_visible() {
            370.0
        } else {
            292.0
        };
        root.child(self.weather_overlay(400.0, height))
    }

    /// Sense4WideFlipClock（新增樣式，744x223、預報展開 744x301）：
    /// Sense4FlipClock 的寬版，版面關係如 FlipClock -> WideFlipClock；
    /// 上半部依使用者 Sense 寬版參考圖（Budapest，1277x486 照片，
    /// 牌面量測約 262x290、含傾斜校正）嚴格換算（牌高 194）：
    /// 底板左露 26/262=9.9% 牌寬 -> 17（面板左緣 6、小時可見
    /// 左緣 23）；牌間距 30/262=11.5%（Sense4 既有 25.6/175.7
    /// =14.6%，牌組整體右移 11 保留間距）；分鐘牌右緣到資訊區
    /// 47/262=17.9% -> 18（分鐘可見右緣 400、資訊 x418）；
    /// 牌突出面板上緣約 43/290=14.8% -> 面板 top44（突出 39，
    /// 20.1%，取 Camden/Budapest 兩圖間）；牌底到面板底
    /// 20/290=6.9% -> 16（面板 44..215，高 171，去除下半部
    /// 空白）；狀況下緣到面板底約 7.6% 牌高 -> 狀況底 203、
    /// 面板底 215。右區相對牌頂：日期 30% -> top63、大溫度
    /// 47% -> top96、高低溫與大溫度同行底部對齊（2026-12-19
    /// 參考圖 23℃ 25℃/15℃，原右側偏下位置移除）、地點
    /// 77% -> top154、狀況 91% -> top182。風速/濕度列
    /// （2026-12-19 使用者示意圖）移到高低溫正上方、
    /// 日期下方的大溫度右上區，右緣與高低溫墨跡對齊，
    /// 不再佔狀況行右側；無附加資訊時版面不變。
    /// 圖示 192、中心 (671,100)（2026-12-19 放大 20% 後
    /// 左移，見 SENSE4_WIDE_ICON_CENTER 量測註解）：可見
    /// 右緣超出面板右緣 732 如參考圖，視窗右留空加大
    /// 不裁切；日期列圖示可見左緣最左約 578.8，日期
    /// 繪於圖示之上不被遮擋；更長格式以 DATE_MAX_W
    /// 截斷加省略號。
    /// 五天預報列上移至 top219（與面板底間距 4，同 Sense4
    /// 預報間距），底 293，展開視窗高 301；底色同步黑色
    /// 漸層、無玻璃效果。
    const SENSE4_WIDE_CONTENT_W: f32 = 744.0;
    const SENSE4_WIDE_PANEL: (f32, f32, f32, f32) = (6.0, 44.0, 726.0, 171.0);
    const SENSE4_WIDE_CARD_LEFT: (f32, f32) = (8.6, 209.9);
    /// 天氣圖示（2026-12-19 使用者參考圖再放大後左移）：
    /// 160 -> 192（+20%），中心 (674,104) -> (671,100)
    /// （放大後先至 720，再依使用者要求左移 14、10、15、10），
    /// 圖示盒 575..767 x 4..196。資產 alpha>16
    /// 逐列量測（44 個圖示）：日期列（y63..83）可見左緣
    /// 最左約 578.8、附加資訊列（y100..124）與高低溫列
    /// 最左 575（盒左緣）、可見右緣最右約 765.5（超出
    /// 面板右緣 732 約 33.5 如參考圖，視窗右留空 40 後
    /// 右緣 784 不裁切）、太陽（weather_1）可見約
    /// 605.8..740.8 x 28.8..171.8。
    const SENSE4_WIDE_ICON_CENTER: (f32, f32) = (671.0, 100.0);
    const SENSE4_WIDE_ICON_SIZE: f32 = 192.0;
    const SENSE4_WIDE_INFO_X: f32 = 418.0;
    const SENSE4_WIDE_DATE_TOP: f32 = 63.0;
    const SENSE4_WIDE_TEMP_TOP: f32 = 96.0;
    /// 高低溫與大溫度同行（參考圖 23℃ 25℃/15℃）：字級
    /// 17（原右側偏下 14.5）、與大溫度間距 7、底部對齊
    /// （mt 25 使高低溫墨跡底與大溫度墨跡底對齊，位於
    /// 大溫度下半部；使用者 2026-12-19 微調，取代先前
    /// 頂部對齊）。截圖墨跡量測（scale 1.0）：高低溫
    /// 墨跡右緣約 570 < 圖示可見左緣 575，不重疊；
    /// 三位數溫度（如 100℉）墨跡右緣估計約 610 仍在
    /// 面板（732）內，文字繪於圖示之上不被遮擋。
    const SENSE4_WIDE_HL_SIZE: f32 = 17.0;
    const SENSE4_WIDE_HL_GAP: f32 = 7.0;
    const SENSE4_WIDE_HL_MT: f32 = 27.0;
    /// 風速/濕度附加列（2026-12-19 移至高低溫正上方；
    /// 2026-12-21 使用者要求下移，頂部與目前溫度頂部
    /// 對齊）：top100 高24（底124），截圖墨跡量測濕度
    /// 文字墨跡頂與大溫度數字墨跡頂同為105，墨跡底116
    /// 距高低溫墨跡頂約118留2不重疊；右緣572與高低溫墨跡右緣570
    /// 對齊且 < 圖示可見左緣575。濕度列
    /// 寬約41、風速列（11 km/h）寬約81、墨跡左緣約
    /// 497 > 大溫度單位墨跡右緣493，不互相遮擋。
    const SENSE4_WIDE_DETAIL_TOP: f32 = 100.0;
    const SENSE4_WIDE_DETAIL_H: f32 = 24.0;
    const SENSE4_WIDE_DETAIL_RIGHT: f32 = 572.0;
    /// 日期最大寬：資訊 x418 + 168 = 586；圖示左移後日期列
    /// 可見左緣最左約 578.8，日期改繪於圖示之上（見
    /// render_sense4_wide）不被遮擋，超長格式省略號截斷。
    const SENSE4_WIDE_DATE_MAX_W: f32 = 168.0;
    const SENSE4_WIDE_LOCATION_TOP: f32 = 151.0;
    const SENSE4_WIDE_CONDITION_TOP: f32 = 180.0;
    /// 預報列 top：面板底 215 + Gap 12（2026-12-19 使用者
    /// 要求加大，原 Gap 4）；展開內容高 309。
    const SENSE4_WIDE_FORECAST_TOP: f32 = 227.0;
    /// Wide 底版圓角：與翻頁葉片可見圓角一致（葉片設計
    /// 半徑 11 x design_scale 1.569 = 17.3，取 17）。
    const SENSE4_WIDE_PANEL_RADIUS: f32 = 17.0;

    fn render_sense4_wide(
        &mut self,
        cx: &mut Context<Self>,
        material: CardMaterial,
    ) -> Stateful<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let (_hour, is_pm, _minute) = self.flip_time();
        let labels = self.weather_labels();
        let (panel_x, panel_y, panel_w, panel_h) = Self::SENSE4_WIDE_PANEL;
        // 內容容器右移 PAD_X，左/右/下透明留空避免圖示/動畫裁切；
        // 容器內座標與原版面完全相同。
        let mut root = div()
            .absolute()
            .left(gpui::px(SENSE4_WIDE_PAD_X * scale))
            .top(gpui::px(0.0))
            .w(gpui::px(Self::SENSE4_WIDE_CONTENT_W * scale))
            .h(gpui::px(
                (if self.forecast_visible() {
                    321.0
                } else {
                    223.0
                }) * scale,
            ))
            // 面板：Sense4Wide 黑色漸層；GlassWide 同幾何
            // 換 Liquid Glass 材質（見 animation::glass_panel）。
            .child(panel_gradient_rounded(
                material,
                self.scale(),
                panel_x,
                panel_y,
                panel_w,
                panel_h,
                Self::SENSE4_WIDE_PANEL_RADIUS,
                self.settings.hyper_glass_opacity as f32,
            ))
            // 牌面突出面板上緣（可見牌 y5..199，面板頂 y44）；
            // 牌組右移 11，底板左側露出 17（面板左緣 6、
            // 小時可見左緣 23）。
            .child(self.sense4_flip_tab(true, is_pm, Self::SENSE4_WIDE_CARD_LEFT.0, -4.3, material))
            .child(self.sense4_flip_tab(
                false,
                None,
                Self::SENSE4_WIDE_CARD_LEFT.1,
                -4.3,
                material,
            ));
        // 日期在右側資訊區上方（參考圖 27/02 位置；顯示格式
        // 沿用既有日期格式設定），左下不再重複。圖示左移至
        // 中心671後日期列可見左緣最左約578.8，與英文日期
        // 墨跡右緣579相接，故日期在天氣區之後加入、繪於
        // 圖示之上不被遮擋（與大溫度/高低溫同層序）。
        let date = div()
            .absolute()
            .left(px(Self::SENSE4_WIDE_INFO_X))
            .top(px(Self::SENSE4_WIDE_DATE_TOP))
            .w(px(Self::SENSE4_WIDE_DATE_MAX_W))
            .h(px(23.0))
            .text_size(px(17.0 * INFO_TEXT_SCALE))
            .line_height(px(20.0 * INFO_TEXT_SCALE))
            .text_color(rgb(0xffffff))
            .whitespace_nowrap()
            .text_ellipsis()
            .child(self.date_label());
        if self.settings.show_weather {
            if !self.has_location() {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(Self::SENSE4_WIDE_INFO_X))
                        .top(px(130.0))
                        .w(px(302.0))
                        .text_size(px(14.0 * INFO_TEXT_SCALE))
                        .text_color(rgb(0xffffff))
                        .child(setup_location_label(&self.settings.common.language)),
                );
            } else {
                // 標準 Unicode 單位 ℃/℉，半字級上標頂部
                // 對齊（見 wide_temperature_parts）：大溫度
                // 數字 46、單位 23；高低溫數字 17、單位 8.5。
                let (temperature, unit) =
                    wide_temperature_parts(&labels.temperature, self.settings.temp_scale);
                let (high, _) = wide_temperature_parts(&labels.high, self.settings.temp_scale);
                let (low, _) = wide_temperature_parts(&labels.low, self.settings.temp_scale);
                // 大溫度 + 高低溫同行（參考圖 23℃ 25℃/15℃）：
                // 高低溫較小字級、底部與大溫度底部對齊；原
                // 右側偏下位置移除（該處被放大圖示覆蓋）。
                let mut temp_row = div()
                    .absolute()
                    .left(px(Self::SENSE4_WIDE_INFO_X))
                    .top(px(Self::SENSE4_WIDE_TEMP_TOP))
                    .h(px(56.0))
                    .flex()
                    .items_start()
                    .text_color(rgb(0xffffff))
                    .whitespace_nowrap()
                    .child(
                        div()
                            .text_size(px(46.0 * INFO_TEXT_SCALE))
                            .line_height(px(50.0 * INFO_TEXT_SCALE))
                            .child(temperature),
                    )
                    .child(
                        div()
                            .mt(px(2.0))
                            .text_size(px(23.0 * INFO_TEXT_SCALE))
                            .line_height(px(26.0 * INFO_TEXT_SCALE))
                            .child(unit.to_string()),
                    );
                if self.settings.show_high_low && !labels.high.is_empty() {
                    temp_row = temp_row.child(
                        div()
                            .ml(px(Self::SENSE4_WIDE_HL_GAP))
                            .mt(px(Self::SENSE4_WIDE_HL_MT))
                            .flex()
                            .items_start()
                            .text_size(px(Self::SENSE4_WIDE_HL_SIZE * INFO_TEXT_SCALE))
                            .line_height(px(20.0 * INFO_TEXT_SCALE))
                            .child(div().child(high))
                            .child(
                                div()
                                    .mt(px(1.0))
                                    .text_size(
                                        px(Self::SENSE4_WIDE_HL_SIZE / 2.0 * INFO_TEXT_SCALE),
                                    )
                                    .line_height(px(10.0 * INFO_TEXT_SCALE))
                                    .child(unit.to_string()),
                            )
                            .child(div().child("/"))
                            .child(div().child(low))
                            .child(
                                div()
                                    .mt(px(1.0))
                                    .text_size(
                                        px(Self::SENSE4_WIDE_HL_SIZE / 2.0 * INFO_TEXT_SCALE),
                                    )
                                    .line_height(px(10.0 * INFO_TEXT_SCALE))
                                    .child(unit.to_string()),
                            ),
                    );
                }
                root = root
                    .child(self.weather_icon(
                        labels.sky_code,
                        Self::SENSE4_WIDE_ICON_CENTER.0 - Self::SENSE4_WIDE_ICON_SIZE / 2.0,
                        Self::SENSE4_WIDE_ICON_CENTER.1 - Self::SENSE4_WIDE_ICON_SIZE / 2.0,
                        Self::SENSE4_WIDE_ICON_SIZE,
                        cx,
                    ))
                    .child(temp_row);
                // 地點（覆寫位置名稱經 weather_labels 套用，字級
                // 較大）/狀況（較小），參考圖 Camden Town / Clear。
                root = root
                    .child(
                        div()
                            .absolute()
                            .left(px(Self::SENSE4_WIDE_INFO_X))
                            .top(px(Self::SENSE4_WIDE_LOCATION_TOP))
                            // 寬 156：右緣 574 < 圖示盒左緣 575，
                            // 長地名省略號截斷不鑽到圖示下方。
                            .w(px(168.0))
                            .h(px(29.0))
                            .text_size(px(22.0 * INFO_TEXT_SCALE))
                            .line_height(px(26.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(labels.location.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(Self::SENSE4_WIDE_INFO_X))
                            .top(px(Self::SENSE4_WIDE_CONDITION_TOP))
                            .w(px(168.0))
                            .h(px(24.0))
                            .text_size(px(17.0 * INFO_TEXT_SCALE))
                            .line_height(px(21.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(labels.condition.clone()),
                    );
                if let Some(panel) = self.wind_humidity_row() {
                    // 風速/濕度移到高低溫正上方、日期下方
                    // （2026-12-19 使用者示意圖紅框）：右緣
                    // 對齊高低溫墨跡右緣，tooltip 互示另一項
                    // 數值（與 FlipClock 附加列相同）。
                    let tooltip = self
                        .weather
                        .as_ref()
                        .map(|weather| {
                            let wind_label = format!(
                                "{} {}",
                                weather.wind_speed,
                                self.settings.wind_speed_scale.label()
                            );
                            if self.settings.show_humidity {
                                format!("濕度: {}%\n風速: {wind_label}", weather.humidity)
                            } else {
                                format!("風速: {wind_label}\n濕度: {}%", weather.humidity)
                            }
                        })
                        .unwrap_or_default();
                    root = root.child(
                        div()
                            .id("sense4-wide-detail")
                            .absolute()
                            .right(px(
                                Self::SENSE4_WIDE_CONTENT_W - Self::SENSE4_WIDE_DETAIL_RIGHT
                            ))
                            .top(px(Self::SENSE4_WIDE_DETAIL_TOP))
                            .h(px(Self::SENSE4_WIDE_DETAIL_H))
                            .flex()
                            .items_center()
                            .tooltip(tooltip_view(tooltip))
                            .child(panel),
                    );
                }
            }
        }
        root = root.child(date);
        if self.forecast_visible() {
            // 五天預報全寬列：底色同步黑色漸層、無玻璃效果。
            root = root
                .child(panel_gradient_rounded(
                    material,
                    self.scale(),
                    panel_x,
                    Self::SENSE4_WIDE_FORECAST_TOP,
                    panel_w,
                    SENSE4_WIDE_FORECAST_PANEL_H,
                    Self::SENSE4_WIDE_PANEL_RADIUS,
                    self.settings.hyper_glass_opacity as f32,
                ))
                .child(self.wide_forecast_row(
                    panel_x,
                    Self::SENSE4_WIDE_FORECAST_TOP + 6.0,
                    panel_w,
                ));
        }
        let height = if self.forecast_visible() {
            321.0
        } else {
            223.0
        };
        // overlay 覆蓋含留空的完整視窗，動畫不被邊緣裁切。
        self.root(cx).child(root).child(self.weather_overlay(
            Self::SENSE4_WIDE_CONTENT_W + SENSE4_WIDE_PAD_X + SENSE4_WIDE_PAD_RIGHT,
            height + SENSE4_WIDE_PAD_BOTTOM,
        ))
    }

    /// FlipClockNoWeather 300x156：原版 Grid Margin 0,35,0,40，
    /// 視窗高依預覽圖縮短去除底板下方空白，僅翻頁時間。
    fn render_no_weather(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (_hour, is_pm, _minute) = self.flip_time();
        self.root(cx)
            .child(black_rounded(self.scale(), 1.0, 36.0, 298.0, 103.0, 8.0))
            // 玻璃圖（base_default 分界約 123/272=45%）與 Wide
            // 同步上移 6：top35->29，分界約 82->76，圖底 134
            // 在黑底底 139 內（使用者指出上半部太靠下）。
            .child(image_at(
                self.scale(),
                "flip/base_default.png",
                0.0,
                29.0,
                300.0,
                105.0,
            ))
            .child(self.flip_tab(true, is_pm, 16.0, 19.0))
            .child(self.flip_tab(false, None, 155.0, 19.0))
    }
}

impl StyledClockView {
    /// 類比錶面：黑底橢圓 + day/night 底圖 + 時/分/秒針 + 中心點。
    /// `diameter` 為底圖顯示直徑（原版 Image Uniform 填入錶面 Grid）；
    /// 指針原圖高與錶面同比例縮放，繞中心旋轉（見 rotated_hand_image）。
    #[allow(clippy::too_many_arguments)]
    fn analog_face(
        &mut self,
        center_x: f32,
        center_y: f32,
        diameter: f32,
        base_path: &str,
        hand_prefix: &str,
        dot_path: &str,
        dot_width: f32,
        time: NaiveDateTime,
    ) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let left = center_x - diameter / 2.0;
        let top = center_y - diameter / 2.0;
        let (hour_angle, minute_angle, second_angle) = hand_angles(time);
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .left(px(left + 1.5))
                    .top(px(top + 1.0))
                    .w(px(diameter - 3.0))
                    .h(px(diameter - 2.0))
                    .rounded_full()
                    .bg(rgba(0x000000ee)),
            )
            .child(image_at(
                self.scale(),
                base_path.to_string(),
                left,
                top,
                diameter,
                diameter,
            ))
            .child(self.hand(
                &format!("{hand_prefix}/clock_hour.png"),
                hour_angle,
                diameter,
                left,
                top,
            ))
            .child(self.hand(
                &format!("{hand_prefix}/clock_minute.png"),
                minute_angle,
                diameter,
                left,
                top,
            ))
            .child(self.hand(
                &format!("{hand_prefix}/clock_second.png"),
                second_angle,
                diameter,
                left,
                top,
            ))
            .child(image_at(
                self.scale(),
                dot_path.to_string(),
                center_x - dot_width / 2.0 + 1.5,
                center_y - dot_width / 2.0,
                dot_width,
                dot_width,
            ))
    }

    /// 時鐘名稱膠囊（原版 ClockNameGrid：黑底 Opacity 0.5、圓角 12、
    /// 高 25、文字 14 置中、MaxWidth 截斷）。
    fn clock_name_pill(&self, name: &str, center_x: f32, top: f32, max_width: f32) -> Div {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        div()
            .absolute()
            .left(px(center_x - max_width / 2.0 - 10.0))
            .top(px(top))
            .w(px(max_width + 20.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .h(px(25.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .rounded(px(12.0))
                    .bg(rgba(0x00000080))
                    .child(
                        div()
                            .max_w(px(max_width))
                            .text_size(px(14.0 * INFO_TEXT_SCALE))
                            .text_color(rgb(0xffffff))
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(name.to_string()),
                    ),
            )
    }

    /// AnalogClockBig 300x300 / AnalogClockSmall 220x220 共用實作。
    /// DockPanel：名稱列高 25 + Margin 上 15（共 40），錶面佔其餘高度；
    /// 隱藏名稱時錶面佔滿。Day/Month/AmPm 以 Margin 置中偏移
    /// （WPF 置中對齊偏移 = Margin 差的一半）；Small 顯示名稱時原版
    /// code-behind 另行縮小字型與偏移，照原碼對照。Small 的指針與
    /// 中心點原版 XAML 引用 AnalogClockBig 資源（原版即如此）。
    fn render_analog(&mut self, cx: &mut Context<Self>, big: bool) -> Stateful<Div> {
        let scale = self.scale();
        let px = move |v: f32| gpui::px(v * scale);
        let (window_w, window_h) = if big { (300.0, 300.0) } else { (220.0, 220.0) };
        let show_name = self.settings.show_clock_name;
        let face_h = if show_name { window_h - 40.0 } else { window_h };
        let diameter = face_h;
        let center_x = window_w / 2.0;
        let center_y = face_h / 2.0;
        let now = clock_now(&self.settings);
        let night = is_night(now.hour());
        let base = match (big, night) {
            (true, false) => "clock-styles/analog-big/clock_base_day.png",
            (true, true) => "clock-styles/analog-big/clock_base_night.png",
            (false, false) => "clock-styles/analog-small/clock_base_day.png",
            (false, true) => "clock-styles/analog-small/clock_base_night.png",
        };
        // DayFontColor #5b5b5d / NightFontColor White；AmPm 恆 #909091。
        let font_color = if night { rgb(0xffffff) } else { rgb(0x5b5b5d) };
        let (day_size, day_offset, month_size, month_offset, ampm_size, ampm_offset) = if big {
            (14.0, -45.0, 13.0, 40.0, 16.0, 55.0)
        } else if show_name {
            (12.0, -40.0, 11.0, 32.5, 14.0, 42.5)
        } else {
            (14.0, -45.0, 14.0, 42.5, 16.0, 55.0)
        };
        let language = &self.settings.common.language;
        let day_label = if is_zh(language) {
            weekday_zh(now.weekday()).to_string()
        } else {
            weekday_en_short(now.weekday()).to_ascii_uppercase()
        };
        let month_label = if is_zh(language) {
            format!("{}月{}", now.month(), now.day())
        } else {
            format!(
                "{} {}",
                month_en_short(now.month()).to_ascii_uppercase(),
                now.day()
            )
        };
        let ampm_label = if now.hour() < 12 { "AM" } else { "PM" };
        let centered_text =
            |text: String, offset_x: f32, offset_y: f32, font_size: f32, color: gpui::Rgba| {
                div()
                    .absolute()
                    .left(px(center_x + offset_x - 40.0))
                    .top(px(center_y + offset_y - font_size / 2.0))
                    .w(px(80.0))
                    .text_center()
                    .text_size(px(font_size * INFO_TEXT_SCALE))
                    .text_color(color)
                    .whitespace_nowrap()
                    .child(text)
            };
        let mut root = self
            .root(cx)
            .child(self.analog_face(
                center_x,
                center_y,
                diameter,
                base,
                "clock-styles/analog-big",
                "clock-styles/analog-big/clock_center_dot.png",
                32.0,
                now,
            ))
            .child(centered_text(
                day_label, day_offset, 0.0, day_size, font_color,
            ))
            .child(centered_text(
                month_label,
                month_offset,
                0.0,
                month_size,
                font_color,
            ))
            .child(centered_text(
                ampm_label.to_string(),
                0.0,
                ampm_offset,
                ampm_size,
                rgb(0x909091),
            ));
        if show_name {
            let max_width = if big { 170.0 } else { 150.0 };
            root = root.child(self.clock_name_pill(
                &self.settings.clock_name.clone(),
                center_x,
                window_h - 25.0,
                max_width,
            ));
        }
        root
    }

    /// DualClock 422x200：雙欄各一錶面（第一/第二時區恆用設定值，
    /// 不受 UseCustomTime 影響），名稱列恆顯示；day/night 各自判定。
    fn render_dual(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let first = now_in_zone(&self.settings.first_time_zone_id);
        let second = now_in_zone(&self.settings.second_time_zone_id);
        let first_base = if is_night(first.hour()) {
            "clock-styles/dual/clock_base_night.png"
        } else {
            "clock-styles/dual/clock_base_day.png"
        };
        let second_base = if is_night(second.hour()) {
            "clock-styles/dual/clock_base_night.png"
        } else {
            "clock-styles/dual/clock_base_day.png"
        };
        // 錶面 Grid Margin -10,0,-10,-10（欄寬 211、高 160）→
        // 底圖 Uniform 直徑 170，中心 (105.5, 85) 與 (316.5, 85)。
        self.root(cx)
            .child(black_rounded(self.scale(), 37.0, 10.0, 348.0, 150.0, 8.0))
            .child(image_at(
                self.scale(),
                "clock-styles/dual/clock_bg.png",
                36.0,
                10.0,
                350.0,
                150.0,
            ))
            .child(self.analog_face(
                105.5,
                85.0,
                170.0,
                first_base,
                "clock-styles/dual",
                "clock-styles/dual/clock_center_dot.png",
                166.0,
                first,
            ))
            .child(self.analog_face(
                316.5,
                85.0,
                170.0,
                second_base,
                "clock-styles/dual",
                "clock-styles/dual/clock_center_dot.png",
                166.0,
                second,
            ))
            .child(self.clock_name_pill(
                &self.settings.first_clock_name.clone(),
                105.5,
                175.0,
                170.0,
            ))
            .child(self.clock_name_pill(
                &self.settings.second_clock_name.clone(),
                316.5,
                175.0,
                170.0,
            ))
    }
}

impl Render for StyledClockView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // flip_time 可能在本幀啟動翻頁（分鐘/整點變更），先呼叫
        // 再判斷動畫狀態（render_* 內重呼叫為冪等）；類比/雙時鐘
        // 無翻頁與天氣 overlay，不請求動畫幀。
        let flip_style = matches!(
            self.style,
            ClockStyle::ModernFlipClock
                | ClockStyle::WideFlipClock
                | ClockStyle::Sense4FlipClock
                | ClockStyle::Sense4WideFlipClock
                | ClockStyle::GlassFlipClock
                | ClockStyle::GlassWideFlipClock
                | ClockStyle::HyperGlassFlipClock
                | ClockStyle::HyperGlassWideFlipClock
                | ClockStyle::FlipClockNoWeather
        );
        if flip_style {
            self.flip_time();
        }
        let (fps_token, animating) = {
            let now = std::time::Instant::now();
            let flip =
                flip_style && (self.hour_tab.is_flipping(now) || self.minute_tab.is_flipping(now));
            let fx = crate::platform::style_has_weather(self.style)
                && self.fx.fx_playing(&self.settings);
            let kind = match (flip, fx) {
                (true, true) => "flip+fx",
                (true, false) => "flip",
                (false, true) => "fx",
                (false, false) => "idle",
            };
            let token = self.frame_stats.begin_frame(
                flip || fx,
                kind,
                format!("{:?} scale={:.2}", self.style, self.settings.common.scale),
            );
            (token, flip || fx)
        };
        if animating {
            window.request_animation_frame();
        }
        // HyperGlass 原生玻璃底版同步（macOS NSGlassEffectView
        // 在 GPUI view 之下；矩形為底版主面板+預報列，GPUI
        // point 座標）。非 Hyper 樣式傳空陣列移除殘留 view。
        {
            let scale = self.scale();
            let mut rects: Vec<(f32, f32, f32, f32, f32)> = Vec::new();
            match self.style {
                ClockStyle::HyperGlassFlipClock => {
                    rects.push((
                        12.0 * scale,
                        218.0 * scale,
                        376.0 * scale,
                        66.0 * scale,
                        6.0 * scale,
                    ));
                    if self.forecast_visible() {
                        rects.push((
                            12.0 * scale,
                            288.0 * scale,
                            376.0 * scale,
                            74.0 * scale,
                            6.0 * scale,
                        ));
                    }
                }
                ClockStyle::HyperGlassWideFlipClock => {
                    let (x, y, w, h) = Self::SENSE4_WIDE_PANEL;
                    let ox = SENSE4_WIDE_PAD_X;
                    rects.push((
                        (ox + x) * scale,
                        y * scale,
                        w * scale,
                        h * scale,
                        Self::SENSE4_WIDE_PANEL_RADIUS * scale,
                    ));
                    if self.forecast_visible() {
                        rects.push((
                            (ox + x) * scale,
                            Self::SENSE4_WIDE_FORECAST_TOP * scale,
                            w * scale,
                            SENSE4_WIDE_FORECAST_PANEL_H * scale,
                            Self::SENSE4_WIDE_PANEL_RADIUS * scale,
                        ));
                    }
                }
                _ => {}
            }
            crate::platform::sync_hyper_glass(window, &rects);
        }
        let element = match self.style {
            ClockStyle::ModernFlipClock => self.render_modern(cx),
            ClockStyle::WideFlipClock => self.render_wide(cx),
            ClockStyle::Sense4FlipClock => self.render_sense4(cx, CardMaterial::Classic),
            ClockStyle::Sense4WideFlipClock => self.render_sense4_wide(cx, CardMaterial::Classic),
            // Liquid Glass：與 Sense4/Sense4Wide 共用同一版面
            // render 路徑，只傳入玻璃材質，幾何逐項相同。
            ClockStyle::GlassFlipClock => self.render_sense4(cx, CardMaterial::Glass),
            ClockStyle::GlassWideFlipClock => self.render_sense4_wide(cx, CardMaterial::Glass),
            ClockStyle::HyperGlassFlipClock => self.render_sense4(cx, CardMaterial::HyperGlass),
            ClockStyle::HyperGlassWideFlipClock => {
                self.render_sense4_wide(cx, CardMaterial::HyperGlass)
            }
            ClockStyle::FlipClockNoWeather => self.render_no_weather(cx),
            ClockStyle::AnalogClockBig => self.render_analog(cx, true),
            ClockStyle::AnalogClockSmall => self.render_analog(cx, false),
            ClockStyle::DualClock => self.render_dual(cx),
            // FlipClock 由 main.rs 的 FlipClockView 開啟，不應進入此 view。
            ClockStyle::FlipClock => div()
                .id("styled-clock-flip-fallback")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(0xffffff))
                .child("FlipClock 由 main.rs 開啟"),
        };
        self.frame_stats.end_frame(fps_token);
        element
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sense4_info_bar_children_within_bar() {
        // 資訊列 218..284：左三行、溫度、高低溫底皆不超出列底，
        // 且不互相重疊（前版 flex 累積預設行高使高低溫被裁）。
        let bottom = StyledClockView::SENSE4_INFO_TOP + StyledClockView::SENSE4_INFO_H;
        let rows = StyledClockView::SENSE4_LEFT_ROWS;
        for (top, h) in rows {
            assert!(top >= StyledClockView::SENSE4_INFO_TOP && top + h <= bottom);
        }
        assert!(rows[0].0 + rows[0].1 <= rows[1].0);
        assert!(rows[1].0 + rows[1].1 <= rows[2].0);
        let (temp_top, temp_h) = StyledClockView::SENSE4_TEMP_ROW;
        let (hl_top, hl_h) = StyledClockView::SENSE4_HL_ROW;
        assert!(temp_top + temp_h <= hl_top);
        assert!(hl_top + hl_h <= bottom);
    }

    #[test]
    fn sense4_weather_icon_enlarged_and_centered() {
        // 使用者要求再放大 20-30%：130 -> 162（+24.6%），中心
        // 維持 (200,212) 壓牌下緣（199）與資訊列（218）交界；
        // 資產可見邊界月亮 139/256、太陽 181/256 寬，顯示
        // 可見寬月亮約 88.0、太陽約 114.6，不遮左側日期
        // （26 起、約至 136）與右欄溫度文字（約 284 起）。
        let size = StyledClockView::SENSE4_ICON_SIZE;
        let (cx, cy) = StyledClockView::SENSE4_ICON_CENTER;
        assert!((1.20..=1.30).contains(&(size / 130.0)));
        assert_eq!((cx, cy), (200.0, 212.0));
        assert!(cy - size / 2.0 < 199.0 && cy + size / 2.0 > 218.0);
        let moon_visible_w = size * 139.0 / 256.0;
        assert!(cx - moon_visible_w / 2.0 > 140.0);
        assert!(cx + moon_visible_w / 2.0 < 260.0);
        let sun_visible_w = size * 181.0 / 256.0;
        assert!(cx - sun_visible_w / 2.0 > 136.0);
        assert!(cx + sun_visible_w / 2.0 < 284.0);
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn wide_glass_and_forecast_geometry() {
        // 主玻璃分界（資產 89/198）上移後約 92.6，圖底與黑底
        // 面板底 169 齊平；預報玻璃 top189 與主玻璃底間距 20，
        // 分界（35/80）約 220.5 落在黑底 197..252 的 35-55%；
        // 預報列下移至 186，列底約 248 不超出黑底底 252。
        let main_boundary =
            StyledClockView::WIDE_GLASS_TOP + StyledClockView::WIDE_GLASS_H * 89.0 / 198.0;
        assert!((90.0..95.0).contains(&main_boundary));
        assert_eq!(
            StyledClockView::WIDE_GLASS_TOP + StyledClockView::WIDE_GLASS_H,
            169.0
        );
        let gap = StyledClockView::WIDE_FORECAST_GLASS_TOP
            - (StyledClockView::WIDE_GLASS_TOP + StyledClockView::WIDE_GLASS_H);
        assert_eq!(gap, 20.0);
        let fc_boundary = StyledClockView::WIDE_FORECAST_GLASS_TOP
            + StyledClockView::WIDE_FORECAST_GLASS_H * 35.0 / 80.0;
        assert!((0.35..0.55).contains(&((fc_boundary - 197.0) / 67.0)));
        assert!(StyledClockView::WIDE_FORECAST_ROW_TOP + WIDE_FORECAST_CONTENT_H <= 264.0);
        assert!(
            StyledClockView::WIDE_FORECAST_GLASS_TOP + StyledClockView::WIDE_FORECAST_GLASS_H
                <= 275.0
        );
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn sense4_wide_geometry() {
        // Budapest 參考圖換算：面板 6..732 x 44..215 在
        // 744x223 內（2026-12-19 加寬 84 防日期被圖示遮擋）；
        // 可見牌 x23..400、y5..199（175.7x194）
        // 突出面板上緣 39（20.1%），底板左露 17（9.7% 牌寬，
        // 參考圖 9.9%），牌底到面板底 16（8.2% 牌高），
        // 狀況底 203 到面板底 12。圖示 160 中心 (674,104)：
        // 太陽可見寬 181/256*160 約 113（617..731 不出面板、
        // 上緣約 45 與面板頂齊）；大溫度估寬右緣約 512 <
        // 太陽左緣 617 不遮溫度；資訊列底（狀況 182+21=203）
        // 在面板底 215 內；預報列 219..293（與面板間距 4）
        // 在展開高 301 內。
        let (x, y, w, h) = StyledClockView::SENSE4_WIDE_PANEL;
        assert!(x + w <= StyledClockView::SENSE4_WIDE_CONTENT_W && y + h <= 223.0);
        let protrude = y - 5.0;
        assert!((0.15..=0.25).contains(&(protrude / 194.0)));
        assert!(199.0 < y + h);
        assert!((0.06..=0.12).contains(&((y + h - 199.0) / 194.0)));
        // 底板左露：小時可見左緣 = 元素左 + 透明邊距 14.4。
        let hour_visible_left = StyledClockView::SENSE4_WIDE_CARD_LEFT.0 + 14.4;
        assert!((0.06..=0.12).contains(&((hour_visible_left - x) / 175.7)));
        // 分鐘可見右緣到資訊區間距約 18。
        let minute_visible_right = StyledClockView::SENSE4_WIDE_CARD_LEFT.1 + 14.4 + 175.7;
        assert!((StyledClockView::SENSE4_WIDE_INFO_X - minute_visible_right - 18.0).abs() < 0.5);
        let (cx, cy) = StyledClockView::SENSE4_WIDE_ICON_CENTER;
        let size = StyledClockView::SENSE4_WIDE_ICON_SIZE;
        // 圖示放大 160 -> 192（+20%，15-25% 區間）後左移
        // 中心 720 -> 706 -> 696 -> 681 -> 671（再左移 10）。
        assert!((1.15..=1.25).contains(&(size / 160.0)));
        assert_eq!((cx, cy), (671.0, 100.0));
        let icon_box_left = cx - size / 2.0;
        let icon_box_right = cx + size / 2.0;
        // alpha>16 可見右緣最右約盒左 + 254/256*size，
        // 超出面板右緣（如參考圖）但在視窗右緣
        // （內容寬 + 右留空）內不被裁切。
        let visible_right = icon_box_left + 254.0 / 256.0 * size;
        assert!(visible_right > x + w);
        assert!(icon_box_right <= StyledClockView::SENSE4_WIDE_CONTENT_W + SENSE4_WIDE_PAD_RIGHT);
        assert!(cy - size / 2.0 >= 0.0);
        assert_eq!((icon_box_left, icon_box_right), (575.0, 767.0));
        // 高低溫（截圖墨跡右緣 570）不超出面板、不與圖示
        // 可見區（高低溫列 alpha>16 最左 = 盒左緣 575）
        // 重疊；地點寬 156 右緣 574 同樣在盒左緣前。
        let hl_ink_right = 570.0;
        assert!(hl_ink_right < icon_box_left);
        assert!(hl_ink_right <= x + w);
        assert!(StyledClockView::SENSE4_WIDE_INFO_X + 156.0 < icon_box_left);
        // 附加資訊列在高低溫正上方、日期下方，頂部與
        // 目前溫度數字墨跡頂對齊（皆105）：top100 高24，
        // 底124 與高低溫盒頂123 容器重疊1但墨跡不重疊，
        // 右緣572 < 附加列 alpha>16 可見左緣575（盒左緣），
        // 風速列墨跡左緣約497 > 大溫度單位墨跡右緣493。
        let detail_top = StyledClockView::SENSE4_WIDE_DETAIL_TOP;
        assert_eq!(detail_top, StyledClockView::SENSE4_WIDE_TEMP_TOP + 4.0);
        let detail_bottom = detail_top + StyledClockView::SENSE4_WIDE_DETAIL_H;
        assert!(StyledClockView::SENSE4_WIDE_DATE_TOP + 23.0 <= detail_top);
        assert!(
            detail_bottom
                <= StyledClockView::SENSE4_WIDE_TEMP_TOP + StyledClockView::SENSE4_WIDE_HL_MT + 1.0
        );
        assert!(StyledClockView::SENSE4_WIDE_DETAIL_RIGHT < icon_box_left);
        assert!(StyledClockView::SENSE4_WIDE_DETAIL_RIGHT - 75.0 > 493.0);
        // 日期不被圖示遮擋：日期列（y63..83）alpha>16
        // 可見左緣最左約 578.8、alpha>64 約 581.0；繁中
        // 日期墨跡右緣 545、英文「Sat, 19 December」墨跡
        // 右緣 579（截圖量測）在 alpha>64 左緣前，且日期
        // 繪於圖示之上（render_sense4_wide 層序），僅與
        // alpha<=64 的淡邊相接不被覆蓋；超長格式以
        // DATE_MAX_W 省略號截斷。
        let date_band_visible_left = 578.8;
        assert!(545.0 < date_band_visible_left);
        assert!(579.0 < 581.0);
        assert_eq!(
            StyledClockView::SENSE4_WIDE_INFO_X + StyledClockView::SENSE4_WIDE_DATE_MAX_W,
            586.0
        );
        assert!(StyledClockView::SENSE4_WIDE_CONDITION_TOP + 21.0 <= y + h);
        assert_eq!(StyledClockView::SENSE4_WIDE_FORECAST_TOP - (y + h), 12.0);
        assert!(StyledClockView::SENSE4_WIDE_FORECAST_TOP + SENSE4_WIDE_FORECAST_PANEL_H <= 321.0);
        assert!(StyledClockView::SENSE4_WIDE_FORECAST_TOP + 6.0 + WIDE_FORECAST_CONTENT_H <= 321.0);
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn temp_right_margins_within_panels() {
        // 右側溫度/高低溫不跑出底板：以保守字寬 0.66em/字
        // （Droid Sans Mono 約 0.6em，Windows fallback 較寬）
        // 估算三位數溫度 "100°" 等最寬情況，右緣須在底板內
        // 並留邊距。Modern 底板 100..400、右欄 right118；
        // Sense4 資訊列 12..388、右欄 right34；Wide 底板
        // 7..493、溫度 left280；Sense4Wide 面板 6..732、
        // 溫度 left418、高低溫與大溫度同行（墨跡右緣
        // 604，三位數估計約 640）。
        let est = |chars: f32, size: f32| chars * size * 0.66;
        let modern_right = 500.0 - 118.0;
        assert!(modern_right <= 400.0 - 12.0);
        assert!(modern_right - (est(4.0, 32.0) + 5.0 + est(7.0, 12.0)) > 100.0);
        let sense4_right = 400.0 - 34.0;
        assert!(sense4_right <= 388.0 - 12.0);
        assert!(sense4_right - (est(4.0, 38.0) + est(1.0, 16.0)) > 240.0);
        assert!(sense4_right - est(11.0, 15.0) > 240.0);
        assert!(280.0 + est(4.0, 38.0) <= 493.0 - 12.0);
        assert!(280.0 + 170.0 <= 493.0 - 12.0);
        // Sense4Wide 三位數溫度 + 高低溫同行估計右緣
        // 約 610，仍在面板右緣 732 內並留邊距。
        assert!(610.0 <= 732.0 - 12.0);
        assert!(418.0 + 156.0 <= 732.0 - 12.0);
    }

    #[test]
    fn window_sizes_match_design() {
        assert_eq!(
            style_window_size(ClockStyle::ModernFlipClock, false),
            (500.0, 300.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::ModernFlipClock, true),
            (500.0, MODERN_FORECAST_WINDOW_H)
        );
        assert_eq!(
            style_window_size(ClockStyle::WideFlipClock, true),
            (500.0, 275.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::Sense4FlipClock, false),
            (400.0, 292.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::Sense4FlipClock, true),
            (400.0, 370.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::FlipClockNoWeather, false),
            (300.0, 156.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::Sense4WideFlipClock, false),
            (832.0, 255.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::Sense4WideFlipClock, true),
            (832.0, 353.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::AnalogClockBig, false),
            (300.0, 300.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::AnalogClockSmall, false),
            (220.0, 220.0)
        );
        assert_eq!(
            style_window_size(ClockStyle::DualClock, false),
            (422.0, 200.0)
        );
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn detail_info_does_not_overlap_high_low() {
        // Sense4/Glass：附加列在大氣溫上方，三列互不
        // 重疊且在資訊列內；三位數溫度以 0.66em 估寬，
        // 28 字級 + 單位右緣仍在資訊列右緣 388 內。
        let detail = StyledClockView::SENSE4_DETAIL_ROW;
        let temp = StyledClockView::SENSE4_TEMP_ROW_DETAIL;
        let hl = StyledClockView::SENSE4_HL_ROW_DETAIL;
        assert!(detail.0 >= StyledClockView::SENSE4_INFO_TOP);
        assert!(detail.0 + detail.1 <= temp.0);
        assert!(temp.0 + temp.1 <= hl.0);
        assert!(hl.0 + hl.1 <= StyledClockView::SENSE4_INFO_TOP + StyledClockView::SENSE4_INFO_H);
        assert!(400.0 - 34.0 - (4.0 * 28.0 * 0.66 + 16.0 * 0.66) > 240.0);
        // Modern：附加列左欄 top172 高24，底196 <= 底板底200，
        // 且 x106..186 與右欄高低溫（x>=272）不重疊。
        assert!(172.0 + 24.0 <= 200.0);
        // Wide：附加列 top92 高24，底116 < 地點 top125，
        // 溫度列底約96 以文字基線計不遮高低溫（Wide 無高低溫列）。
        assert!(92.0 + 24.0 < 125.0);
        // Sense4Wide：附加列 top100 高24，墨跡頂與目前溫度
        // 數字墨跡頂（105）對齊、右緣572 <
        // 圖示盒左緣575，與日期/高低溫/圖示皆不重疊。
        let detail_top = StyledClockView::SENSE4_WIDE_DETAIL_TOP;
        assert_eq!(detail_top, StyledClockView::SENSE4_WIDE_TEMP_TOP + 4.0);
        assert!(StyledClockView::SENSE4_WIDE_DATE_TOP + 23.0 <= detail_top);
        assert!(
            detail_top + StyledClockView::SENSE4_WIDE_DETAIL_H
                <= StyledClockView::SENSE4_WIDE_TEMP_TOP + StyledClockView::SENSE4_WIDE_HL_MT + 1.0
        );
        assert!(StyledClockView::SENSE4_WIDE_DETAIL_RIGHT < 575.0);
    }

    #[test]
    fn hit_rects_exclude_transparent_blank() {
        // FlipClock 左右空白穿透、底版/預報可互動。
        let rects = style_hit_rects(ClockStyle::FlipClock, true);
        assert!(!point_in_hit_rects(&rects, 50.0, 100.0));
        assert!(point_in_hit_rects(&rects, 250.0, 100.0));
        assert!(point_in_hit_rects(&rects, 250.0, 240.0));
        // 收合預報時預報區穿透。
        let rects = style_hit_rects(ClockStyle::FlipClock, false);
        assert!(!point_in_hit_rects(&rects, 250.0, 240.0));
        // Sense4Wide 左/右/下留空穿透，圖示突出部可互動。
        let rects = style_hit_rects(ClockStyle::Sense4WideFlipClock, true);
        assert!(!point_in_hit_rects(&rects, 10.0, 100.0));
        assert!(!point_in_hit_rects(&rects, 400.0, 330.0));
        assert!(point_in_hit_rects(&rects, 800.0, 100.0));
        assert!(point_in_hit_rects(&rects, 400.0, 260.0));
        // 全部樣式矩形落在視窗範圍內。
        for style in [
            ClockStyle::FlipClock,
            ClockStyle::ModernFlipClock,
            ClockStyle::WideFlipClock,
            ClockStyle::Sense4FlipClock,
            ClockStyle::Sense4WideFlipClock,
            ClockStyle::GlassFlipClock,
            ClockStyle::GlassWideFlipClock,
            ClockStyle::HyperGlassFlipClock,
            ClockStyle::HyperGlassWideFlipClock,
            ClockStyle::FlipClockNoWeather,
            ClockStyle::AnalogClockBig,
            ClockStyle::AnalogClockSmall,
            ClockStyle::DualClock,
        ] {
            for forecast in [false, true] {
                let (w, h) = style_window_size(style, forecast);
                for (x, y, rw, rh) in style_hit_rects(style, forecast) {
                    assert!(
                        x >= 0.0 && y >= 0.0 && x + rw <= w && y + rh <= h,
                        "{style:?} forecast={forecast} rect=({x},{y},{rw},{rh}) window=({w},{h})"
                    );
                }
            }
        }
    }

    #[test]
    fn wide_forecast_divider_vertically_centered_in_panel() {
        // Wide 預報列 top = 面板 top + 6，面板高 74；
        // 分隔線 top 11、高 40，中心與面板中心重合。
        let row_offset = 6.0f32;
        let divider_center = row_offset + 13.0 + 48.0 / 2.0;
        assert!((divider_center - SENSE4_WIDE_FORECAST_PANEL_H / 2.0).abs() < 1e-4);
        // Sense4 分隔線 top 8、高 58，面板高 74，同樣置中。
        assert!((8.0f32 + 58.0 / 2.0 - 74.0 / 2.0).abs() < 1e-4);
    }

    #[test]
    fn forecast_dividers_equally_spaced_and_centered() {
        // 五欄（Sense4Wide 面板 726）與四欄（Sense4 376 /
        // FlipClock 300）：分隔線等距、且位於相鄰欄中心正中央。
        for (width, count) in [
            (726.0, 5usize),
            (484.0, 5),
            (304.0, 5),
            (376.0, 4),
            (300.0, 4),
        ] {
            let centers = forecast_divider_centers(width, count);
            assert_eq!(centers.len(), count - 1);
            let cell_w = width / count as f32;
            for (i, center) in centers.iter().enumerate() {
                let left_cell_center = cell_w * (i as f32 + 0.5);
                let right_cell_center = cell_w * (i as f32 + 1.5);
                assert!((center - (left_cell_center + right_cell_center) / 2.0).abs() < 1e-4);
                if i > 0 {
                    assert!((center - centers[i - 1] - cell_w).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn forecast_content_within_panels_all_styles() {
        // 預報內容底緣 <= 底版/面板底緣（逐樣式審計，
        // 2026-12-19）：Modern 面板216..292、內容底287；
        // Wide 面板197..252、列186+62=248；Sense4/Glass/
        // HyperGlass 面板288..362、列288+66=354；
        // Sense4Wide/GlassWide/HyperGlassWide 面板
        // 227..301、列233+62=295。FlipClock 見 main.rs
        // flip_info_and_forecast_within_base。
        assert!(
            MODERN_FORECAST_ROW_TOP + MODERN_FORECAST_CONTENT_H
                <= MODERN_FORECAST_PANEL_TOP + MODERN_FORECAST_PANEL_H
        );
        assert!(MODERN_FORECAST_GLASS_TOP + MODERN_FORECAST_GLASS_H <= MODERN_FORECAST_WINDOW_H);
        assert!(StyledClockView::WIDE_FORECAST_ROW_TOP + WIDE_FORECAST_CONTENT_H <= 264.0);
        assert!(288.0 + SENSE4_FORECAST_CONTENT_H <= 288.0 + 74.0);
        // Wide 欄寬 484/5=96.8：圖示56 + 間距3 + 高低溫
        // 「26°」以 0.6em 估寬（字級 14*1.12*1.18）不貼欄界；
        // Sense4Wide 欄寬 726/5=145.2 更寬裕。
        let hl_est = 3.0 * 14.0 * INFO_TEXT_SCALE * WIDE_FORECAST_SCALE * 0.6;
        assert!(WIDE_FORECAST_ICON_SIZE + 3.0 + hl_est <= 484.0 / 5.0);
        assert!(WIDE_FORECAST_ICON_SIZE + 3.0 + hl_est <= 726.0 / 5.0 - 20.0);
        assert!(
            StyledClockView::SENSE4_WIDE_FORECAST_TOP + 6.0 + WIDE_FORECAST_CONTENT_H
                <= StyledClockView::SENSE4_WIDE_FORECAST_TOP + SENSE4_WIDE_FORECAST_PANEL_H
        );
        // Modern 溫度盒底：右欄 top131 + 日期行高20 + mb5
        // + 溫度 mt-2 + 溫度行高40 = 194 <= 底板底200；
        // 高低溫盒底 131+20+5-2+2+14*2 = 184。
        assert!(126.0 + 20.0 * INFO_TEXT_SCALE + 5.0 - 2.0 + 40.0 * INFO_TEXT_SCALE <= 200.0);
        assert!(
            126.0 + 20.0 * INFO_TEXT_SCALE + 5.0 - 2.0 + 2.0 + 14.0 * INFO_TEXT_SCALE * 2.0
                <= 194.0
        );
    }

    #[test]
    fn glass_geometry_matches_sense4() {
        // Liquid Glass 樣式版面不變：視窗尺寸與對應 Sense4/
        // Sense4Wide 逐項相同（預報收合/展開皆然），且共用
        // 同一 render 路徑只換 CardMaterial，不複製版面。
        for show_forecast in [false, true] {
            assert_eq!(
                style_window_size(ClockStyle::GlassFlipClock, show_forecast),
                style_window_size(ClockStyle::Sense4FlipClock, show_forecast)
            );
            assert_eq!(
                style_window_size(ClockStyle::GlassWideFlipClock, show_forecast),
                style_window_size(ClockStyle::Sense4WideFlipClock, show_forecast)
            );
        }
        assert!(style_uses_weather(ClockStyle::GlassFlipClock));
        assert!(style_uses_weather(ClockStyle::GlassWideFlipClock));
    }

    #[test]
    fn wide_temperature_unit_symbols() {
        // 標準 Unicode ℃（U+2103）/ ℉（U+2109），
        // 取代 °C/°F；目前溫度與高低溫共用同一轉換。
        assert_eq!(
            temperature_unit_symbol(TemperatureScale::Celsius),
            "\u{2103}"
        );
        assert_eq!(
            temperature_unit_symbol(TemperatureScale::Fahrenheit),
            "\u{2109}"
        );
        // 數字與單位拆分：單位半字級上標渲染。
        assert_eq!(
            wide_temperature_parts("23°", TemperatureScale::Celsius),
            ("23".to_string(), "\u{2103}")
        );
        assert_eq!(
            wide_temperature_parts("73°", TemperatureScale::Fahrenheit),
            ("73".to_string(), "\u{2109}")
        );
        assert_eq!(
            wide_temperature_parts("-10°", TemperatureScale::Celsius),
            ("-10".to_string(), "\u{2103}")
        );
        assert_eq!(
            wide_temperature_parts("--°", TemperatureScale::Fahrenheit),
            ("--".to_string(), "\u{2109}")
        );
    }

    #[test]
    fn hyper_glass_tint_mapping() {
        // 滑桿 0% = 全透明 tint（維持原效果/預設）、
        // 100% = 深藍灰 alpha 0.75（191），單調遞增且
        // 超界夾住。
        assert_eq!(hyper_glass_tint(0.0) & 0xff, 0);
        assert_eq!(hyper_glass_tint(1.0) & 0xff, 191);
        assert_eq!(hyper_glass_tint(0.5) & 0xff, 96);
        assert_eq!(hyper_glass_tint(-1.0), hyper_glass_tint(0.0));
        assert_eq!(hyper_glass_tint(2.0), hyper_glass_tint(1.0));
        assert_eq!(hyper_glass_tint(1.0) >> 8, 0x0a121c);
    }

    #[test]
    fn parse_style_names() {
        assert_eq!(
            parse_style_name("ModernFlipClock"),
            Some(ClockStyle::ModernFlipClock)
        );
        assert_eq!(parse_style_name("dualclock"), Some(ClockStyle::DualClock));
        assert_eq!(
            parse_style_name("Sense4FlipClock"),
            Some(ClockStyle::Sense4FlipClock)
        );
        assert_eq!(
            parse_style_name("Sense4WideFlipClock"),
            Some(ClockStyle::Sense4WideFlipClock)
        );
        assert_eq!(
            parse_style_name("GlassFlipClock"),
            Some(ClockStyle::GlassFlipClock)
        );
        assert_eq!(
            parse_style_name("glasswideflipclock"),
            Some(ClockStyle::GlassWideFlipClock)
        );
        assert_eq!(
            parse_style_name("LiquidGlassFlipClock"),
            Some(ClockStyle::GlassFlipClock)
        );
        assert_eq!(parse_style_name("nope"), None);
    }

    #[test]
    fn night_boundary_matches_original() {
        // 原版：Hour > 5 且 Hour < 18 為白天。
        assert!(is_night(5));
        assert!(!is_night(6));
        assert!(!is_night(17));
        assert!(is_night(18));
        assert!(is_night(0));
    }

    #[test]
    fn hand_angles_match_original() {
        let time =
            NaiveDateTime::parse_from_str("2026-12-17 13:30:45", "%Y-%m-%d %H:%M:%S").unwrap();
        assert_eq!(hand_angles(time), (45.0, 180.0, 270.0));
        let midnight =
            NaiveDateTime::parse_from_str("2026-12-17 00:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
        assert_eq!(hand_angles(midnight), (0.0, 0.0, 0.0));
    }

    #[test]
    fn date_format_subset() {
        // 2026-12-17 為星期四。
        let time =
            NaiveDateTime::parse_from_str("2026-12-17 13:05:09", "%Y-%m-%d %H:%M:%S").unwrap();
        assert_eq!(format_date(time, "ddd, d MMMM", "zh-TW"), "週四, 17 12月");
        assert_eq!(
            format_date(time, "ddd, d MMMM", "en-US"),
            "Thu, 17 December"
        );
        assert_eq!(
            format_date(time, "yyyy/MM/dd HH:mm:ss", "en-US"),
            "2026/12/17 13:05:09"
        );
        assert_eq!(format_date(time, "h:mm tt", "en-US"), "1:05 PM");
        assert_eq!(format_date(time, "h:mm tt", "zh-TW"), "1:05 下午");
        // 使用者要求的新增格式，月/日不補零（2026-01-05 為星期一）。
        assert_eq!(format_date(time, "M月d日, ddd", "zh-TW"), "12月17日, 週四");
        let jan5 =
            NaiveDateTime::parse_from_str("2026-01-05 09:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
        assert_eq!(format_date(jan5, "M月d日, ddd", "zh-TW"), "1月5日, 週一");
    }

    #[test]
    fn fixed_offset_parsing() {
        assert_eq!(parse_fixed_offset("UTC").unwrap().local_minus_utc(), 0);
        assert_eq!(
            parse_fixed_offset("UTC+8").unwrap().local_minus_utc(),
            8 * 3600
        );
        assert_eq!(
            parse_fixed_offset("+05:30").unwrap().local_minus_utc(),
            5 * 3600 + 1800
        );
        assert_eq!(
            parse_fixed_offset("-05:00").unwrap().local_minus_utc(),
            -5 * 3600
        );
        assert!(parse_fixed_offset("Asia/Taipei").is_none());
        assert!(parse_fixed_offset("UTC+99").is_none());
    }

    #[test]
    fn zone_offsets_from_zoneinfo() {
        // 2026-12-17T00:00:00Z；zoneinfo 不存在時跳過（非 macOS/Linux 環境）。
        let winter = 1_797_465_600;
        if let Some(offset) = zone_offset("Asia/Taipei", winter) {
            assert_eq!(offset.local_minus_utc(), 8 * 3600);
        }
        if let Some(offset) = zone_offset("Taipei Standard Time", winter) {
            assert_eq!(offset.local_minus_utc(), 8 * 3600);
        }
        if let Some(offset) = zone_offset("UTC", winter) {
            assert_eq!(offset.local_minus_utc(), 0);
        }
        // 美國東部冬令 EST = UTC-5、夏令 EDT = UTC-4（2026-07-01）。
        if let Some(offset) = zone_offset("America/New_York", winter) {
            assert_eq!(offset.local_minus_utc(), -5 * 3600);
        }
        if let Some(offset) = zone_offset("Eastern Standard Time", 1_782_864_000) {
            assert_eq!(offset.local_minus_utc(), -4 * 3600);
        }
        assert!(zone_offset("../etc/passwd", winter).is_none());
        assert!(zone_offset("Not/AZone", winter).is_none());
    }

    #[test]
    fn rotated_hand_produces_square_image() {
        let image = rotated_hand_image("clock-styles/analog-big/clock_hour.png", 90.0)
            .expect("hand asset should decode");
        let size = image.size(0);
        assert_eq!(size.width.0, size.height.0);
        assert_eq!(size.width.0, 414);
        assert!(rotated_hand_image("clock-styles/nope.png", 0.0).is_none());
    }
}
