//! Options 視窗（對應原版 FlipClockOptions / AnalogClockOptions /
//! DualClockOptions，依目前樣式開啟對應者）。
//!
//! macOS 版面為刻意差異（使用者要求）：捨棄原版頂部頁籤，改為
//! macOS 系統設定式左側邊欄分類導覽 + 右側分組卡片，Liquid Glass
//! 風格（vibrancy 毛玻璃 + 半透明卡片），深/淺色跟隨系統外觀；
//! 共用框架在 `htchome_ui::settings_ui`，之後 Weather/News/Photos
//! 的 Options 共用。分類對齊原版：Flip = 一般/天氣/樣式/附加元件/關於；
//! Analog、Dual = 一般/樣式/附加元件/關於（一般內容依種類不同）。
//! 介面字串內建繁體中文（台灣）翻譯，依語言設定切換（zh-* 用繁中）。
//! 編輯先進 draft，OK/Apply 才寫入 [`SharedState`]、存 JSON 並即時套用
//! （主視窗 resize / 層級 / 透明度 / tray / Dock / 開機啟動；樣式變更則
//! 重開主視窗，對應原版「變更樣式後自動重啟 widget」）。Cancel 不套用。
//! Apply 按鈕在有變更時才啟用（原版行為）。
//!
//! 文字輸入（地點搜尋、時鐘名稱）使用 gpui-kit `gpui-base` Input
//! （GPUI 本身無輸入框；該 Input 已在 ssh-key-manager spike 驗證繁中 IME）。
//! 滑桿以分段點擊實作（GPUI 無 slider 元件），刻度對齊原版 TickFrequency。
//! 下拉選單以展開清單實作（時區清單為常用 IANA 時區，非 Windows 時區清單）。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate};
use gpui::{
    Anchor, App, Bounds, Context, Entity, Image, ImageFormat, ObjectFit, PathPromptOptions, Pixels,
    SharedString, Window, anchored, canvas, deferred, div, img, point, prelude::*, px, rgba,
};
use gpui_kit::base::input::{Input, InputEvent, InputState};
use htchome_core::providers::{MsnProvider, WttrProvider, provider_by_name};
use htchome_core::settings::{ClockSettings, ClockStyle};
use htchome_core::weather::{LocationData, TemperatureScale, WindSpeedScale};
use htchome_ui::settings_ui::{
    GlassTheme, IS_WINDOWS, default_font, section_title, sidebar_item, tr,
};

use crate::menu::refresh_app_menus;
use crate::platform::{
    ALL_STYLES, OptionsKind, SharedState, apply_main_window_behavior, open_url, set_window_icon,
    style_label, style_window_size, sync_autostart, sync_dock_icon, sync_status_item,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    General,
    Weather,
    Style,
    Extras,
    About,
}

impl Tab {
    fn label(self, language: &str) -> &'static str {
        match self {
            Tab::General => tr(language, "General", "一般"),
            Tab::Weather => tr(language, "Weather", "天氣"),
            Tab::Style => tr(language, "Style", "樣式"),
            Tab::Extras => tr(language, "Extras", "附加元件"),
            Tab::About => tr(language, "About", "關於"),
        }
    }

    /// 側邊欄圖示（字形 + 系統設定式色塊）。
    fn icon(self) -> (&'static str, u32) {
        match self {
            Tab::General => ("⚙", 0x8e8e93ff),
            Tab::Weather => ("☀", 0x0a84ffff),
            Tab::Style => ("◐", 0xbf5af2ff),
            Tab::Extras => ("⧉", 0xff9f0aff),
            Tab::About => ("ⓘ", 0x64d2ffff),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dropdown {
    TimeZone,
    FirstTimeZone,
    SecondTimeZone,
    DateFormat,
    Language,
    Provider,
    Font,
}

/// 原版 FlipClockOptions 的 dateFormats（.NET 格式字串），外加一項
/// 使用者要求的新增格式「12月17日, 週四」（月/日不補零、數字與
/// 月/日之間不加空格；非中文語言時星期用英文、月/日字樣保留）。
pub const DATE_FORMATS: [&str; 8] = [
    "M/d/yyyy",
    "d/M/yyyy",
    "yyyy/M/d",
    "ddd, MMM d",
    "ddd, d MMMM",
    "dddd, MMM d",
    "dddd, d MMMM",
    "M月d日, ddd",
];

/// 語言清單（原版由安裝目錄語言資料夾掃描；Rust 版先列已支援/常見者）。
/// 目前僅天氣 caption 與日期名稱依語言切換，介面文字尚未多語系化。
pub const LANGUAGES: [(&str, &str); 6] = [
    ("en-US", "English (United States)"),
    ("zh-TW", "繁體中文（臺灣）"),
    ("zh-CN", "简体中文（中国）"),
    ("ru-RU", "Русский (Россия)"),
    ("he-IL", "עברית (ישראל)"),
    ("ar-SA", "العربية (المملكة العربية السعودية)"),
];

/// 常用 IANA 時區（原版為 Windows 系統時區清單；設定值存 IANA id）。
pub const TIME_ZONES: [(&str, &str); 40] = [
    ("UTC", "(UTC) Coordinated Universal Time"),
    ("Asia/Taipei", "(UTC+08:00) Taipei"),
    ("Asia/Shanghai", "(UTC+08:00) Beijing, Shanghai"),
    ("Asia/Hong_Kong", "(UTC+08:00) Hong Kong"),
    ("Asia/Singapore", "(UTC+08:00) Singapore"),
    ("Asia/Tokyo", "(UTC+09:00) Tokyo"),
    ("Asia/Seoul", "(UTC+09:00) Seoul"),
    ("Asia/Bangkok", "(UTC+07:00) Bangkok"),
    ("Asia/Jakarta", "(UTC+07:00) Jakarta"),
    ("Asia/Kolkata", "(UTC+05:30) Kolkata"),
    ("Asia/Dubai", "(UTC+04:00) Dubai"),
    ("Asia/Karachi", "(UTC+05:00) Karachi"),
    ("Asia/Dhaka", "(UTC+06:00) Dhaka"),
    ("Australia/Sydney", "(UTC+10:00) Sydney"),
    ("Australia/Perth", "(UTC+08:00) Perth"),
    ("Pacific/Auckland", "(UTC+12:00) Auckland"),
    ("Europe/London", "(UTC+00:00) London"),
    ("Europe/Paris", "(UTC+01:00) Paris"),
    ("Europe/Berlin", "(UTC+01:00) Berlin"),
    ("Europe/Moscow", "(UTC+03:00) Moscow"),
    ("Europe/Istanbul", "(UTC+03:00) Istanbul"),
    ("Africa/Cairo", "(UTC+02:00) Cairo"),
    ("Africa/Johannesburg", "(UTC+02:00) Johannesburg"),
    ("America/New_York", "(UTC-05:00) New York"),
    ("America/Chicago", "(UTC-06:00) Chicago"),
    ("America/Denver", "(UTC-07:00) Denver"),
    ("America/Los_Angeles", "(UTC-08:00) Los Angeles"),
    ("America/Anchorage", "(UTC-09:00) Anchorage"),
    ("Pacific/Honolulu", "(UTC-10:00) Honolulu"),
    ("America/Toronto", "(UTC-05:00) Toronto"),
    ("America/Vancouver", "(UTC-08:00) Vancouver"),
    ("America/Mexico_City", "(UTC-06:00) Mexico City"),
    ("America/Sao_Paulo", "(UTC-03:00) São Paulo"),
    ("America/Argentina/Buenos_Aires", "(UTC-03:00) Buenos Aires"),
    ("Asia/Manila", "(UTC+08:00) Manila"),
    ("Asia/Ho_Chi_Minh", "(UTC+07:00) Ho Chi Minh"),
    ("Asia/Kuala_Lumpur", "(UTC+08:00) Kuala Lumpur"),
    ("Europe/Madrid", "(UTC+01:00) Madrid"),
    ("Europe/Rome", "(UTC+01:00) Rome"),
    ("Asia/Jerusalem", "(UTC+02:00) Jerusalem"),
];

pub const PROVIDERS: [&str; 3] = ["OpenMeteo", "MSN", "Wttr"];

/// 以 .NET 日期格式字串格式化（支援原版 7 種格式用到的 token）。
/// `language` 以 zh 開頭時星期/月份用中文，否則英文（原版依 culture）。
pub fn format_dotnet_date(format: &str, date: NaiveDate, language: &str) -> String {
    let zh = language.to_ascii_lowercase().starts_with("zh");
    let weekday_full = match (date.weekday(), zh) {
        (chrono::Weekday::Mon, true) => "星期一",
        (chrono::Weekday::Tue, true) => "星期二",
        (chrono::Weekday::Wed, true) => "星期三",
        (chrono::Weekday::Thu, true) => "星期四",
        (chrono::Weekday::Fri, true) => "星期五",
        (chrono::Weekday::Sat, true) => "星期六",
        (chrono::Weekday::Sun, true) => "星期日",
        (chrono::Weekday::Mon, false) => "Monday",
        (chrono::Weekday::Tue, false) => "Tuesday",
        (chrono::Weekday::Wed, false) => "Wednesday",
        (chrono::Weekday::Thu, false) => "Thursday",
        (chrono::Weekday::Fri, false) => "Friday",
        (chrono::Weekday::Sat, false) => "Saturday",
        (chrono::Weekday::Sun, false) => "Sunday",
    };
    let weekday_short = if zh {
        match date.weekday() {
            chrono::Weekday::Mon => "週一",
            chrono::Weekday::Tue => "週二",
            chrono::Weekday::Wed => "週三",
            chrono::Weekday::Thu => "週四",
            chrono::Weekday::Fri => "週五",
            chrono::Weekday::Sat => "週六",
            chrono::Weekday::Sun => "週日",
        }
    } else {
        &weekday_full[..3]
    };
    let month_full_en = [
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
    ][(date.month() - 1) as usize];
    let month_full = if zh {
        format!("{}月", date.month())
    } else {
        month_full_en.to_string()
    };
    let month_short = if zh {
        month_full.clone()
    } else {
        month_full_en[..3].to_string()
    };
    // 長 token 先替換，避免 dddd 被 ddd 部分吃掉；以佔位符避免遞迴替換。
    format
        .replace("dddd", "\u{1}")
        .replace("ddd", "\u{2}")
        .replace("MMMM", "\u{3}")
        .replace("MMM", "\u{4}")
        .replace("yyyy", &format!("{:04}", date.year()))
        .replace('M', &date.month().to_string())
        .replace('d', &date.day().to_string())
        .replace('\u{1}', weekday_full)
        .replace('\u{2}', weekday_short)
        .replace('\u{3}', &month_full)
        .replace('\u{4}', &month_short)
}

fn style_preview_bytes(style: ClockStyle) -> &'static [u8] {
    match style {
        ClockStyle::FlipClock => include_bytes!("../../../assets/previews/flipclock_preview.png"),
        ClockStyle::AnalogClockBig => {
            include_bytes!("../../../assets/previews/analogclockbig_preview.png")
        }
        ClockStyle::AnalogClockSmall => {
            include_bytes!("../../../assets/previews/analogclocksmall_preview.png")
        }
        ClockStyle::DualClock => include_bytes!("../../../assets/previews/dualclock_preview.png"),
        ClockStyle::ModernFlipClock => {
            include_bytes!("../../../assets/previews/modernsense_preview.png")
        }
        ClockStyle::WideFlipClock => {
            include_bytes!("../../../assets/previews/wideflipclock_preview.png")
        }
        ClockStyle::FlipClockNoWeather => {
            include_bytes!("../../../assets/previews/flipclocknoweather_preview.png")
        }
        ClockStyle::Sense4FlipClock => {
            include_bytes!("../../../assets/previews/sense4flipclock_preview.png")
        }
        // 新增樣式無原版預覽圖：以英文介面實際畫面擷取製作
        // （HTCHOME_CAPTURE_PNG render_to_image，白底合成，
        // 507x205（2026-12-19 底框加寬後重拍），與其他預覽圖同風格）。
        ClockStyle::Sense4WideFlipClock => {
            include_bytes!("../../../assets/previews/sense4wideflipclock_preview.png")
        }
        // 新增 Liquid Glass 樣式無原版預覽圖：同 Sense4Wide，
        // 以英文介面實際畫面擷取製作（白底合成）。
        ClockStyle::GlassFlipClock => {
            include_bytes!("../../../assets/previews/glassflipclock_preview.png")
        }
        ClockStyle::GlassWideFlipClock => {
            include_bytes!("../../../assets/previews/glasswideflipclock_preview.png")
        }
        ClockStyle::HyperGlassFlipClock => {
            include_bytes!("../../../assets/previews/hyperglassflipclock_preview.png")
        }
        ClockStyle::HyperGlassWideFlipClock => {
            include_bytes!("../../../assets/previews/hyperglasswideflipclock_preview.png")
        }
    }
}

#[derive(Debug, Clone)]
struct ExtraInfo {
    title: String,
    developer: String,
    version: String,
    path: PathBuf,
    removable: bool,
}

/// Extras 安裝目錄：macOS `~/Library/Application Support/HTC Home/Extras/`；
/// Windows `%APPDATA%\HTC Home\Extras\`。
fn extras_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("HTC Home/Extras"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Library/Application Support/HTC Home/Extras"))
    }
}

/// 掃描已安裝 Extras（原版 ExtrasManager 掃描 Extras 目錄的 .ext.xml），
/// 另掃 exe 同層 `Extras/`。
fn scan_extras() -> Vec<ExtraInfo> {
    let mut dirs = Vec::new();
    if let Some(dir) = extras_dir() {
        dirs.push(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("Extras"));
        }
    }
    let mut extras = Vec::new();
    for (index, dir) in dirs.iter().enumerate() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !name.ends_with(".ext.xml") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let pick = |tag: &str| -> String {
                let open = format!("<{tag}>");
                let close = format!("</{tag}>");
                text.split(&open)
                    .nth(1)
                    .and_then(|rest| rest.split(&close).next())
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            };
            let title = pick("Title");
            extras.push(ExtraInfo {
                title: if title.is_empty() {
                    name.trim_end_matches(".ext.xml").to_string()
                } else {
                    title
                },
                developer: pick("Developer"),
                version: pick("Version"),
                path,
                removable: index == 0,
            });
        }
    }
    extras
}

pub struct OptionsView {
    shared: Entity<SharedState>,
    kind: OptionsKind,
    draft: ClockSettings,
    dirty: bool,
    tab: Tab,
    open_dropdown: Option<Dropdown>,
    /// 各下拉按鈕的視窗座標 bounds（canvas prepaint 每幀寫入），
    /// 供展開清單以 anchored overlay 定位：清單浮在內容與底部
    /// 按鈕列之上、下方空間不足時自動向上展開，不再被捲動容器
    /// 底部裁切（2026-12-19 修正字型下拉被按鈕列遮住）。
    dropdown_bounds: std::rc::Rc<std::cell::RefCell<[Option<Bounds<Pixels>>; 7]>>,
    /// 地點搜尋結果清單的錨點 bounds（同上 overlay 定位）。
    search_anchor_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    search_input: Entity<InputState>,
    /// 覆寫位置名稱輸入（設定→天氣，留空顯示選取地區名稱）。
    override_name_input: Entity<InputState>,
    /// Windows NavigationView 頂部搜尋框（過濾分類；macOS 不顯示）。
    nav_search_input: Entity<InputState>,
    clock_name_input: Entity<InputState>,
    first_name_input: Entity<InputState>,
    second_name_input: Entity<InputState>,
    search_results: Vec<LocationData>,
    search_status: String,
    searching: bool,
    search_generation: u64,
    extras: Vec<ExtraInfo>,
    extras_selected: Option<usize>,
    extras_confirm_delete: bool,
    status_message: String,
    /// 系統外觀是否深色（render 時依 window.appearance 更新）。
    dark: bool,
    /// 系統已安裝字型 family（開啟設定時列舉、去重排序），
    /// 供「字型」下拉選單；第一項另加「預設」。
    system_fonts: Vec<String>,
}

impl OptionsView {
    pub fn new(
        shared: Entity<SharedState>,
        kind: OptionsKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Windows：標題列/工作列顯示原版 app icon（非通用圖示）。
        set_window_icon(window);
        let draft = shared.read(cx).settings.clone();
        let shared_for_close = shared.clone();
        window.on_window_should_close(cx, move |window, cx| {
            let bounds = window.bounds();
            shared_for_close.update(cx, |state, _| {
                state.settings.common.options_width = bounds.size.width.as_f32() as f64;
                state.settings.common.options_height = bounds.size.height.as_f32() as f64;
                state.options_window = None;
                let _ = state.save();
            });
            true
        });
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                &draft.common.language,
                "Type the name of your location",
                "輸入地點名稱",
            ))
        });
        let override_name = draft.location_name_override.clone();
        let override_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(
                    &draft.common.language,
                    "Leave empty to show the selected location name",
                    "留空則顯示選取的地區名稱",
                ))
                .default_value(override_name)
        });
        let nav_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                &draft.common.language,
                "Find a setting",
                "尋找設定",
            ))
        });
        cx.subscribe(
            &nav_search_input,
            |_this, _state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        )
        .detach();
        let clock_name = draft.clock_name.clone();
        let clock_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(
                    &draft.common.language,
                    "Type the name of your clock",
                    "輸入時鐘名稱",
                ))
                .default_value(clock_name)
        });
        let first_name = draft.first_clock_name.clone();
        let first_name_input = cx.new(|cx| InputState::new(window, cx).default_value(first_name));
        let second_name = draft.second_clock_name.clone();
        let second_name_input = cx.new(|cx| InputState::new(window, cx).default_value(second_name));

        // 地點搜尋：輸入 >2 字元後 debounce 800ms 自動搜尋（原版 1500ms）。
        cx.subscribe(
            &search_input,
            |this, state, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let query = state.read(cx).value().to_string();
                    this.search_generation = this.search_generation.wrapping_add(1);
                    let generation = this.search_generation;
                    if query.chars().count() > 2 {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(800))
                                .await;
                            let _ = this.update(cx, |this, cx| {
                                if this.search_generation == generation {
                                    this.start_search(cx);
                                }
                            });
                        })
                        .detach();
                    } else {
                        this.search_results.clear();
                        this.search_status.clear();
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.start_search(cx),
                _ => {}
            },
        )
        .detach();
        for input in [
            &clock_name_input,
            &first_name_input,
            &second_name_input,
            &override_name_input,
        ] {
            cx.subscribe(input, |this, _state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.mark_dirty(cx);
                }
            })
            .detach();
        }

        // 系統匣 About 指定的分類優先；其次驗證用
        // HTCHOME_OPTIONS_TAB=weather|style|extras|about（預設一般）。
        let initial_tab = {
            let requested = shared.update(cx, |state, _| state.options_tab_request.take());
            match requested.or_else(|| {
                std::env::var("HTCHOME_OPTIONS_TAB")
                    .ok()
                    .map(|value| match value.as_str() {
                        "weather" => "weather",
                        "style" => "style",
                        "extras" => "extras",
                        "about" => "about",
                        _ => "",
                    })
            }) {
                Some("weather") => Tab::Weather,
                Some("style") => Tab::Style,
                Some("extras") => Tab::Extras,
                Some("about") => Tab::About,
                _ => Tab::General,
            }
        };

        Self {
            shared,
            kind,
            draft,
            dirty: false,
            tab: initial_tab,
            // 驗證用：HTCHOME_OPEN_DROPDOWN=font 預開字型下拉
            // （截圖驗證清單/滾輪行為；一般啟動不設）。
            open_dropdown: match std::env::var("HTCHOME_OPEN_DROPDOWN").as_deref() {
                Ok("font") => Some(Dropdown::Font),
                Ok("date-format") => Some(Dropdown::DateFormat),
                _ => None,
            },
            dropdown_bounds: std::rc::Rc::new(std::cell::RefCell::new([None; 7])),
            search_anchor_bounds: std::rc::Rc::new(std::cell::Cell::new(None)),
            search_input,
            override_name_input,
            nav_search_input,
            clock_name_input,
            first_name_input,
            second_name_input,
            search_results: Vec::new(),
            search_status: String::new(),
            searching: false,
            search_generation: 0,
            extras: scan_extras(),
            extras_selected: None,
            extras_confirm_delete: false,
            status_message: String::new(),
            dark: false,
            system_fonts: {
                // 列舉系統字型 family：去空白、去重、不分大小寫
                // 排序（GPUI all_font_names 含內嵌 Droid 字型）。
                let mut names: Vec<String> = cx
                    .text_system()
                    .all_font_names()
                    .into_iter()
                    .map(|name| name.trim().to_string())
                    .filter(|name| !name.is_empty())
                    .collect();
                names.sort_by_cached_key(|name| name.to_lowercase());
                names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                names
            },
        }
    }

    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }

    fn start_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).value().to_string();
        if query.trim().is_empty() {
            return;
        }
        self.searching = true;
        self.search_status = tr(&self.draft.common.language, "Searching…", "搜尋中…").to_string();
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        let provider_name = self.draft.provider.clone();
        let language = self.draft.common.language.clone();
        let temp_scale = self.draft.temp_scale;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // MSN/Wttr 搜尋結果溫度依設定單位換算（core 的
                    // get_locations_with_scale；trait 版固定攝氏），
                    // OpenMeteo 搜尋不回傳溫度。
                    match provider_name.as_str() {
                        "MSN" => MsnProvider
                            .get_locations_with_scale(&query, &language, temp_scale)
                            .map_err(|e| e.to_string()),
                        "Wttr" | "wttr.in" => WttrProvider
                            .get_locations_with_scale(&query, &language, temp_scale)
                            .map_err(|e| e.to_string()),
                        _ => provider_by_name(&provider_name)
                            .get_locations(&query, &language)
                            .map_err(|e| e.to_string()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search_generation != generation {
                    return;
                }
                this.searching = false;
                match result {
                    Ok(locations) => {
                        this.search_status = if locations.is_empty() {
                            tr(
                                &this.draft.common.language,
                                "No locations found. Try another keyword or provider.",
                                "找不到地點，請換個關鍵字或供應商再試。",
                            )
                            .to_string()
                        } else if htchome_ui::settings_ui::is_zh(&this.draft.common.language) {
                            format!("找到 {} 個地點，點選以套用。", locations.len())
                        } else {
                            format!("Found {} locations. Click to apply.", locations.len())
                        };
                        this.search_results = locations;
                    }
                    Err(message) => {
                        this.search_status =
                            if htchome_ui::settings_ui::is_zh(&this.draft.common.language) {
                                format!("搜尋失敗：{message}")
                            } else {
                                format!("Search failed: {message}")
                            };
                        this.search_results.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// 套用 draft：寫入 SharedState、存檔、同步平台行為、即時套用到主視窗。
    /// 樣式變更時重開主視窗（原版重啟 widget）；語言變更即時套用於天氣/日期，
    /// 介面文字多語系化尚未實作（原版需重啟）。
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 文字輸入欄位收進 draft。
        self.draft.clock_name = self.clock_name_input.read(cx).value().to_string();
        self.draft.location_name_override = self.override_name_input.read(cx).value().to_string();
        self.draft.first_clock_name = self.first_name_input.read(cx).value().to_string();
        self.draft.second_clock_name = self.second_name_input.read(cx).value().to_string();
        // 原版：切到 Modern/Wide/Sense4 且有地點時自動開啟預報列。
        if matches!(
            self.draft.style,
            ClockStyle::ModernFlipClock
                | ClockStyle::WideFlipClock
                | ClockStyle::Sense4FlipClock
                | ClockStyle::Sense4WideFlipClock
                | ClockStyle::GlassFlipClock
                | ClockStyle::GlassWideFlipClock
                | ClockStyle::HyperGlassFlipClock
                | ClockStyle::HyperGlassWideFlipClock
        ) && self
            .draft
            .location_code
            .as_deref()
            .is_some_and(|code| !code.is_empty())
        {
            self.draft.show_forecast = true;
        }
        // Options 視窗尺寸記憶（原版 WindowClosed 存 OptionsWidth/Height）。
        let bounds = window.bounds();
        self.draft.common.options_width = bounds.size.width.as_f32() as f64;
        self.draft.common.options_height = bounds.size.height.as_f32() as f64;

        let draft = self.draft.clone();
        let (old, settings, main_window, no_icon, config_path) =
            self.shared.update(cx, |state, cx| {
                let old = state.settings.clone();
                // 位置以目前主視窗為準，避免 draft 快照覆蓋拖曳後的位置。
                let mut next = draft;
                next.common.left = old.common.left;
                next.common.top = old.common.top;
                let style_changed = old.style != next.style;
                state.settings = next;
                if style_changed {
                    state.clear_style_override();
                }
                state.request_refresh();
                cx.notify();
                (
                    old,
                    state.settings.clone(),
                    state.main_window,
                    state.no_icon,
                    state.config.path.clone(),
                )
            });

        let mut notes = Vec::new();
        if let Err(error) = self.shared.read(cx).save() {
            notes.push(
                if htchome_ui::settings_ui::is_zh(&settings.common.language) {
                    format!("設定存檔失敗：{error}")
                } else {
                    format!("Failed to save settings: {error}")
                },
            );
        }
        if old.common.autostart != settings.common.autostart {
            if let Err(error) = sync_autostart(settings.common.autostart, config_path.as_deref()) {
                notes.push(
                    if htchome_ui::settings_ui::is_zh(&settings.common.language) {
                        format!("開機啟動設定失敗：{error}")
                    } else {
                        format!("Failed to configure autostart: {error}")
                    },
                );
            } else if settings.common.autostart {
                notes.push(
                    tr(
                        &settings.common.language,
                        "LaunchAgent created; will start at next login.",
                        "已建立 LaunchAgent，下次登入自動啟動。",
                    )
                    .to_string(),
                );
            }
        }
        sync_status_item(settings.common.use_tray_icon && !no_icon);
        sync_dock_icon(&settings, no_icon);
        refresh_app_menus(&self.shared, cx);

        if old.style != settings.style {
            crate::reopen_main_window(&self.shared, cx);
            notes.push(
                if htchome_ui::settings_ui::is_zh(&settings.common.language) {
                    format!(
                        "樣式已切換為 {}，主視窗已重開。",
                        style_label(settings.style)
                    )
                } else {
                    format!(
                        "Style changed to {}; main window reopened.",
                        style_label(settings.style)
                    )
                },
            );
        } else if let Some(handle) = main_window {
            let settings_for_window = settings.clone();
            let _ = handle.update(cx, |_, main_window, _| {
                main_window.resize(style_window_size(&settings_for_window));
                apply_main_window_behavior(main_window, &settings_for_window, true);
            });
        }
        if old.common.language != settings.common.language {
            notes.push(
                tr(
                    &settings.common.language,
                    "Language applied.",
                    "語言已套用。",
                )
                .to_string(),
            );
        }
        self.dirty = false;
        self.status_message = if notes.is_empty() {
            tr(
                &settings.common.language,
                "Applied and saved.",
                "已套用並儲存。",
            )
            .to_string()
        } else {
            notes.join(" ")
        };
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 關閉時記住 Options 尺寸（不套用其他 draft 變更）。
        let bounds = window.bounds();
        self.shared.update(cx, |state, _| {
            state.settings.common.options_width = bounds.size.width.as_f32() as f64;
            state.settings.common.options_height = bounds.size.height.as_f32() as f64;
            state.options_window = None;
            let _ = state.save();
        });
        window.remove_window();
    }
}

// ---- 共用控件（macOS 系統設定式：分組卡片列、開關、圓角控制元件）----

impl OptionsView {
    fn theme(&self) -> GlassTheme {
        GlassTheme::from_appearance(if self.dark {
            gpui::WindowAppearance::Dark
        } else {
            gpui::WindowAppearance::Light
        })
    }

    fn heading(&self, text: &'static str) -> impl IntoElement {
        section_title(self.theme(), text)
    }

    fn note(&self, text: impl Into<SharedString>) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .mt_1()
            .px_1()
            .text_size(px(12.0))
            .text_color(self.theme().secondary)
            .child(text.into())
    }

    /// 設定列 + macOS 開關（原版 checkbox 的系統設定式呈現，語意不變）。
    fn checkbox(
        &self,
        id: &'static str,
        label: &'static str,
        checked: bool,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme();
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .mt_1()
            .px_3()
            .py_2()
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.card_bg)
            .cursor_pointer()
            .opacity(if enabled { 1.0 } else { 0.45 })
            .on_click(on_click)
            .child(div().flex_1().text_size(px(13.0)).child(label))
            .child(
                div()
                    .w(px(44.0))
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .px(px(2.0))
                    .bg(if checked {
                        theme.accent
                    } else {
                        theme.track_bg
                    })
                    .child(
                        div()
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .bg(rgba(0xffffffff))
                            .ml(if checked { px(18.0) } else { px(0.0) }),
                    ),
            )
    }

    fn radio(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        selected: bool,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .opacity(if enabled { 1.0 } else { 0.45 })
            .on_click(on_click)
            .child(
                div()
                    .w(px(18.0))
                    .h(px(18.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_full()
                    .bg(theme.control_bg)
                    .child(
                        div()
                            .w(px(10.0))
                            .h(px(10.0))
                            .rounded_full()
                            .bg(if selected {
                                theme.accent
                            } else {
                                rgba(0x00000000)
                            }),
                    ),
            )
            .child(div().text_size(px(13.0)).child(label.into()))
    }

    fn button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        enabled: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        self.button_styled(id, label, enabled, false, on_click)
    }

    fn button_styled(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        enabled: bool,
        primary: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme();
        div()
            .id(id)
            .min_w(px(72.0))
            .h(px(28.0))
            .px_3()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(if primary { theme.accent } else { theme.border })
            .rounded(px(if IS_WINDOWS { 4.0 } else { 999.0 }))
            .bg(if primary {
                theme.accent
            } else {
                theme.control_bg
            })
            .text_color(if primary {
                rgba(0xffffffff)
            } else {
                theme.text
            })
            .text_size(px(13.0))
            .cursor_pointer()
            .opacity(if enabled { 1.0 } else { 0.45 })
            .hover(|style| style.bg(theme.selection_bg))
            .on_click(on_click)
            .child(label.into())
    }

    fn input_frame(&self, input: Input) -> impl IntoElement {
        let theme = self.theme();
        div()
            .w_full()
            .mt_1()
            .px_2()
            .py_1()
            .border_1()
            .border_color(theme.border)
            .rounded(px(8.0))
            .bg(theme.control_bg)
            .child(input)
    }
}

impl OptionsView {
    /// 分段滑桿：點選刻度設定值（刻度對齊原版 TickFrequency）。
    #[allow(clippy::too_many_arguments)]
    fn slider(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        enabled: bool,
        setter: fn(&mut ClockSettings, f64),
    ) -> impl IntoElement {
        let count = ((max - min) / step).round() as usize + 1;
        let mut row = div()
            .flex()
            .gap(px(2.0))
            .mt_1()
            .opacity(if enabled { 1.0 } else { 0.45 });
        for index in 0..count {
            let segment_value = min + step * index as f64;
            let filled = segment_value <= value + f64::EPSILON;
            row = row.child(
                div()
                    .id((id, index))
                    .flex_1()
                    .h(px(6.0))
                    .rounded_full()
                    .bg(if filled {
                        self.theme().accent
                    } else {
                        self.theme().track_bg
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(self.theme().selection_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        if enabled {
                            setter(&mut this.draft, segment_value.min(max));
                            this.mark_dirty(cx);
                        }
                    })),
            );
        }
        row
    }

    #[allow(clippy::too_many_arguments)]
    fn slider_row(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        label: &'static str,
        value_label: String,
        left_label: &'static str,
        right_label: &'static str,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        enabled: bool,
        setter: fn(&mut ClockSettings, f64),
    ) -> impl IntoElement {
        let theme = self.theme();
        div()
            .mt_1()
            .px_3()
            .py_2()
            .rounded(px(10.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.card_bg)
            .child(
                div().flex().gap_2().text_size(px(13.0)).child(label).child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(value_label),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.secondary)
                            .child(left_label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(self.slider(cx, id, value, min, max, step, enabled, setter)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme.secondary)
                            .child(right_label),
                    ),
            )
    }

    /// 下拉選單：按鈕展開清單點選（原版 ComboBox）。
    fn dropdown(
        &self,
        cx: &mut Context<Self>,
        kind: Dropdown,
        current_label: String,
        items: Vec<(String, String)>,
        enabled: bool,
        setter: fn(&mut ClockSettings, &str),
    ) -> impl IntoElement {
        self.dropdown_impl(cx, kind, current_label, items, enabled, setter, false)
    }

    /// 字型下拉：每項右側附該字型渲染的預覽樣本（名稱本身與
    /// 下拉一般文字維持設定頁預設字型；「預設」項以預設鏈渲染）。
    fn font_dropdown(
        &self,
        cx: &mut Context<Self>,
        current_label: String,
        items: Vec<(String, String)>,
        setter: fn(&mut ClockSettings, &str),
    ) -> impl IntoElement {
        self.dropdown_impl(cx, Dropdown::Font, current_label, items, true, setter, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn dropdown_impl(
        &self,
        cx: &mut Context<Self>,
        kind: Dropdown,
        current_label: String,
        items: Vec<(String, String)>,
        enabled: bool,
        setter: fn(&mut ClockSettings, &str),
        font_preview: bool,
    ) -> impl IntoElement {
        let theme = self.theme();
        let open = self.open_dropdown == Some(kind) && enabled;
        // 按鈕 bounds 捕捉（canvas overlay 不攔截點擊）：清單以
        // anchored overlay 貼齊按鈕下方展開，下方空間不足（會超出
        // 視窗）時 GPUI 自動翻到按鈕上方；deferred 繪製層在內容與
        // 底部按鈕列之上且不受捲動容器裁切。
        let bounds_cell = self.dropdown_bounds.clone();
        let capture = canvas(
            move |bounds, _window, _cx| {
                bounds_cell.borrow_mut()[kind as usize] = Some(bounds);
            },
            |_bounds, _state, _window, _cx| {},
        )
        .absolute()
        .inset_0();
        let mut col = div()
            .mt_1()
            .opacity(if enabled { 1.0 } else { 0.45 })
            .child(
                div()
                    .id(("dropdown", kind as usize))
                    .relative()
                    .w_full()
                    .px_2()
                    .py_1()
                    .flex()
                    .justify_between()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(px(8.0))
                    .bg(theme.control_bg)
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        if enabled {
                            this.open_dropdown = if this.open_dropdown == Some(kind) {
                                None
                            } else {
                                Some(kind)
                            };
                            cx.notify();
                        }
                    }))
                    .child(current_label)
                    .child("▾")
                    .child(capture),
            );
        if open {
            let mut list = div()
                .id(("dropdown-list", kind as usize))
                .max_h(px(180.0))
                .overflow_y_scroll()
                // 滾輪只捲清單、不傳給外層設定頁 scroll 容器：
                // GPUI bubble 派發由內而外，清單自身 scroll
                // listener 先執行，stop_propagation 阻止頁面連動。
                .on_scroll(|_event, _window, cx| cx.stop_propagation())
                .border_1()
                .border_color(theme.border)
                .rounded(px(8.0))
                .bg(theme.popover_bg());
            let lang = self.draft.common.language.clone();
            for (index, (value, label)) in items.into_iter().enumerate() {
                // 字型預覽樣本涵蓋拉丁/數字/繁中/溫度符號，
                // 以該字型渲染（缺字 fallback 預設鏈、不顯示豆腐）。
                // 系統字型約數百項，樣本短且 GPUI 快取 text layout，
                // 開啟清單不卡頓（實測見 PARITY.md）。
                let preview = font_preview.then(|| {
                    div()
                        .ml_2()
                        .whitespace_nowrap()
                        .text_size(px(13.0))
                        .font(default_font(&lang, &value))
                        .child(tr(&lang, "AaBb 123 21° Preview", "AaBb 123 21° 字型預覽"))
                });
                list = list.child(
                    div()
                        // 字型清單可達數百至上千項，id 間距放大避免
                        // 與其他下拉項目 id 相撞。
                        .id(("dropdown-item", kind as usize * 1_000_000 + index))
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.selection_bg))
                        .on_click(cx.listener(move |this, _event, _window, cx| {
                            setter(&mut this.draft, &value);
                            this.open_dropdown = None;
                            this.mark_dirty(cx);
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(label),
                        )
                        .children(preview),
                );
            }
            let bounds = self.dropdown_bounds.borrow()[kind as usize];
            col = col.child(match bounds {
                Some(bounds) => Self::popover_list(bounds, list.w(bounds.size.width)),
                None => {
                    // 首幀尚無 bounds（如驗證用預開）：先文件流展開，
                    // 下一幀 bounds 捕捉完成後改 overlay。
                    cx.spawn(async |this, cx| {
                        let _ = this.update(cx, |_this, cx| cx.notify());
                    })
                    .detach();
                    list.into_any_element()
                }
            });
        }
        col
    }

    /// 展開清單 overlay：貼齊錨點（下拉按鈕/搜尋錨點）下方，
    /// 下方空間不足以容納清單時自動向上展開；deferred 層浮在
    /// 設定內容與底部按鈕列之上，不被捲動容器裁切。清單內部
    /// 捲動的 stop_propagation 由清單自身處理（見呼叫端）。
    fn popover_list(bounds: Bounds<Pixels>, list: impl IntoElement) -> gpui::AnyElement {
        deferred(
            anchored()
                .attach(bounds, Anchor::BottomLeft)
                .anchor(Anchor::TopLeft)
                .offset(point(px(0.0), px(2.0)))
                .child(list),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn general_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let draft = self.draft.clone();
        let lang = draft.common.language.clone();
        let mut col = div().flex().flex_col();

        // ---- Date & time（Flip / Analog；Dual 為雙時區，見下方）----
        if self.kind != OptionsKind::Dual {
            col = col.child(self.heading(tr(&lang, "Date & time", "日期與時間")));
            col = col.child(self.checkbox(
                "non-system-time",
                tr(&lang, "Use non-system time", "使用非系統時間"),
                draft.use_custom_time,
                true,
                cx.listener(|this, _event, _window, cx| {
                    this.draft.use_custom_time = !this.draft.use_custom_time;
                    this.mark_dirty(cx);
                }),
            ));
            col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "Time zone:",
                "時區：",
            )));
            let tz_label = TIME_ZONES
                .iter()
                .find(|(id, _)| *id == draft.first_time_zone_id)
                .map(|(_, label)| label.to_string())
                .unwrap_or_else(|| draft.first_time_zone_id.clone());
            col = col.child(
                self.dropdown(
                    cx,
                    Dropdown::TimeZone,
                    tz_label,
                    TIME_ZONES
                        .iter()
                        .map(|(id, label)| (id.to_string(), label.to_string()))
                        .collect(),
                    draft.use_custom_time,
                    |settings, value| settings.first_time_zone_id = value.to_string(),
                ),
            );
        } else {
            col = col.child(self.heading(tr(&lang, "Date & time", "日期與時間")));
            col = col.child(self.checkbox(
                "non-system-time",
                tr(&lang, "Use non-system time", "使用非系統時間"),
                draft.use_custom_time,
                true,
                cx.listener(|this, _event, _window, cx| {
                    this.draft.use_custom_time = !this.draft.use_custom_time;
                    this.mark_dirty(cx);
                }),
            ));
            for (label, dropdown_kind, current, setter) in [
                (
                    tr(
                        &lang,
                        "Time zone for the first clock:",
                        "第一個時鐘的時區：",
                    ),
                    Dropdown::FirstTimeZone,
                    draft.first_time_zone_id.clone(),
                    (|settings: &mut ClockSettings, value: &str| {
                        settings.first_time_zone_id = value.to_string()
                    }) as fn(&mut ClockSettings, &str),
                ),
                (
                    tr(
                        &lang,
                        "Time zone for the second clock:",
                        "第二個時鐘的時區：",
                    ),
                    Dropdown::SecondTimeZone,
                    draft.second_time_zone_id.clone(),
                    (|settings: &mut ClockSettings, value: &str| {
                        settings.second_time_zone_id = value.to_string()
                    }) as fn(&mut ClockSettings, &str),
                ),
            ] {
                col = col.child(div().mt_2().child(label));
                let tz_label = TIME_ZONES
                    .iter()
                    .find(|(id, _)| *id == current)
                    .map(|(_, label)| label.to_string())
                    .unwrap_or(current);
                col = col.child(
                    self.dropdown(
                        cx,
                        dropdown_kind,
                        tz_label,
                        TIME_ZONES
                            .iter()
                            .map(|(id, label)| (id.to_string(), label.to_string()))
                            .collect(),
                        draft.use_custom_time,
                        setter,
                    ),
                );
            }
        }

        if self.kind == OptionsKind::Flip {
            col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "Date display format:",
                "日期顯示格式：",
            )));
            let today = Local::now().date_naive();
            col = col.child(
                self.dropdown(
                    cx,
                    Dropdown::DateFormat,
                    format_dotnet_date(&draft.date_format, today, &draft.common.language),
                    DATE_FORMATS
                        .iter()
                        .map(|format| {
                            (
                                format.to_string(),
                                format_dotnet_date(format, today, &draft.common.language),
                            )
                        })
                        .collect(),
                    true,
                    |settings, value| settings.date_format = value.to_string(),
                ),
            );
            col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "Time display format:",
                "時間顯示格式：",
            )));
            col = col.child(
                div()
                    .flex()
                    .gap_4()
                    .ml_4()
                    .mt_1()
                    .child(self.radio(
                        "time-12h",
                        tr(&lang, "12-hour time", "12 小時制"),
                        draft.time_format == 0,
                        true,
                        cx.listener(|this, _event, _window, cx| {
                            this.draft.time_format = 0;
                            this.mark_dirty(cx);
                        }),
                    ))
                    .child(self.radio(
                        "time-24h",
                        tr(&lang, "24-hour time", "24 小時制"),
                        draft.time_format == 1,
                        true,
                        cx.listener(|this, _event, _window, cx| {
                            this.draft.time_format = 1;
                            this.mark_dirty(cx);
                        }),
                    )),
            );
        }

        // ---- UI ----
        col = col.child(self.heading(tr(&lang, "Appearance", "外觀")));
        // 字型：第一項「預設」依語言 fallback 鏈（繁中：蘋方-繁
        // → 更紗黑體 UI TC → 微軟正黑體 UI → Noto Sans CJK TC →
        // Sans；拉丁：Helvetica Neue → Segoe UI → Noto Sans →
        // Arial → Sans），其餘為
        // 系統已安裝字型 family（去重排序，清單可捲動且滾輪不
        // 連動頁面，每項附該字型預覽樣本）。自訂字型只套用時鐘
        // 資訊文字（日期/氣溫/地點/天氣等），設定視窗維持預設
        // 字型；缺字 fallback 到預設鏈，時鐘於套用後生效。
        // 翻頁數字為圖片、維持原版外觀。
        col = col.child(
            div()
                .mt_2()
                .text_size(px(13.0))
                .child(tr(&lang, "Font", "字型").to_string()),
        );
        let font_label = if draft.common.font_family.trim().is_empty() {
            tr(&lang, "Default", "預設").to_string()
        } else {
            draft.common.font_family.clone()
        };
        let mut font_items: Vec<(String, String)> =
            vec![(String::new(), tr(&lang, "Default", "預設").to_string())];
        font_items.extend(
            self.system_fonts
                .iter()
                .map(|name| (name.clone(), name.clone())),
        );
        col = col.child(
            self.font_dropdown(cx, font_label, font_items, |settings, value| {
                settings.common.font_family = value.to_string()
            }),
        );
        col = col.child(self.note(tr(
            &lang,
            "A custom font applies only to clock info text (date, temperature, location, weather), not to this settings window. Missing glyphs fall back to the default order; flip digits keep the original look.",
            "自訂字型只套用時鐘資訊文字（日期、氣溫、地點、天氣資訊），不套用設定視窗。缺字時 fallback 到預設順序；翻頁數字維持原版外觀。",
        )));
        // 圖示切換：macOS 為 Dock/選單列，Windows 為系統匣圖示
        // （勾選顯示系統匣並隱藏工作列按鈕，原版 UseTrayIcon 語意；
        // 套用時 sync_status_item + 視窗 exstyle 即時生效）。
        #[cfg(target_os = "macos")]
        {
            col = col.child(self.checkbox(
                "show-taskbar-icon",
                tr(
                    &lang,
                    "Show icon in Dock (off: menu bar icon)",
                    "在 Dock 中顯示圖示（關閉則顯示選單列圖示）",
                ),
                !draft.common.use_tray_icon,
                true,
                cx.listener(|this, _event, _window, cx| {
                    this.draft.common.use_tray_icon = !this.draft.common.use_tray_icon;
                    this.mark_dirty(cx);
                }),
            ));
        }
        #[cfg(target_os = "windows")]
        {
            col = col.child(self.checkbox(
                "show-tray-icon",
                tr(
                    &lang,
                    "Show icon in system tray (hide taskbar button)",
                    "在系統匣顯示圖示（隱藏工作列按鈕）",
                ),
                draft.common.use_tray_icon,
                true,
                cx.listener(|this, _event, _window, cx| {
                    this.draft.common.use_tray_icon = !this.draft.common.use_tray_icon;
                    this.mark_dirty(cx);
                }),
            ));
        }
        col = col.child(self.checkbox(
            "pin",
            tr(
                &lang,
                "Pin to desktop (not draggable)",
                "釘選在桌面（不可拖曳）",
            ),
            draft.common.pin,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.common.pin = !this.draft.common.pin;
                this.mark_dirty(cx);
            }),
        ));
        col = col.child(self.checkbox(
            "top-most",
            tr(&lang, "Show on top of all windows", "顯示在所有視窗最上層"),
            draft.common.top_most,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.common.top_most = !this.draft.common.top_most;
                this.mark_dirty(cx);
            }),
        ));
        // Aero Glass 開關已移除（使用者 2026-12-19）：玻璃效果
        // 只由樣式決定（Glass=自繪、HyperGlass=真玻璃），
        // 不再有額外開關；use_aero 欄位保留忽略、舊檔相容。
        col = col.child(self.slider_row(
            cx,
            "size-slider",
            tr(&lang, "Widget size:", "Widget 大小："),
            format!("{}%", (draft.common.scale * 100.0).round() as i64),
            tr(&lang, "Smaller", "較小"),
            tr(&lang, "Larger", "較大"),
            draft.common.scale * 100.0,
            20.0,
            // 原版上限 100%；應使用者要求放大為兩倍 200%（高解析度螢幕）。
            200.0,
            5.0,
            true,
            |settings, value| settings.common.scale = value / 100.0,
        ));
        col = col.child(self.slider_row(
            cx,
            "transparency-slider",
            tr(&lang, "Widget transparency:", "Widget 透明度："),
            format!("{}%", ((1.0 - draft.common.opacity) * 100.0).round() as i64),
            tr(&lang, "Less", "較低"),
            tr(&lang, "More", "較高"),
            (1.0 - draft.common.opacity) * 100.0,
            0.0,
            100.0,
            5.0,
            true,
            |settings, value| settings.common.opacity = 1.0 - value / 100.0,
        ));
        col = col.child(self.note(tr(
            &lang,
            "Widget becomes fully opaque while the pointer is over it.",
            "指標移到 Widget 上時會暫時完全不透明。",
        )));
        // HyperGlass 效果濃度（使用者 2026-12-19）：底版
        // 深藍灰 tint 濃度，調高提高白字可視度；0% 為
        // 原效果。僅 HyperGlass/HyperGlassWide 底版，
        // 不影響整體視窗透明度與其他樣式；套用即時反映
        // （SharedState 設定同步至主視窗重繪）。
        col = col.child(self.slider_row(
            cx,
            "hyper-glass-opacity-slider",
            tr(&lang, "HyperGlass effect opacity:", "HyperGlass 效果濃度："),
            format!(
                "{}%",
                (htchome_core::settings::clamp_hyper_glass_opacity(
                    draft.hyper_glass_opacity
                ) * 100.0)
                    .round() as i64
            ),
            tr(&lang, "Clear", "較透"),
            tr(&lang, "Denser", "較濃"),
            htchome_core::settings::clamp_hyper_glass_opacity(draft.hyper_glass_opacity) * 100.0,
            0.0,
            100.0,
            5.0,
            true,
            |settings, value| {
                settings.hyper_glass_opacity =
                    htchome_core::settings::clamp_hyper_glass_opacity(value / 100.0)
            },
        ));
        col = col.child(self.note(tr(
            &lang,
            "Applies to the HyperGlass / HyperGlassWide backplate only; raise it if the white text is hard to read over bright backgrounds.",
            "僅套用 HyperGlass / HyperGlassWide 底版；亮色背景下白字不易辨識時可調高。",
        )));

        // ---- 時鐘名稱（Analog / Dual）----
        if self.kind == OptionsKind::Analog {
            col = col.child(self.checkbox(
                "show-clock-name",
                tr(&lang, "Show clock name", "顯示時鐘名稱"),
                draft.show_clock_name,
                true,
                cx.listener(|this, _event, _window, cx| {
                    this.draft.show_clock_name = !this.draft.show_clock_name;
                    this.mark_dirty(cx);
                }),
            ));
            col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "Clock name:",
                "時鐘名稱：",
            )));
            col = col.child(self.input_frame(Input::new(&self.clock_name_input)));
        }
        if self.kind == OptionsKind::Dual {
            col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "First clock name:",
                "第一個時鐘名稱：",
            )));
            col = col.child(self.input_frame(Input::new(&self.first_name_input)));
            col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "Second clock name:",
                "第二個時鐘名稱：",
            )));
            col = col.child(self.input_frame(Input::new(&self.second_name_input)));
        }

        // ---- Autostart ----
        col = col.child(self.heading(tr(&lang, "Login", "登入")));
        col = col.child(self.checkbox(
            "autostart",
            tr(&lang, "Start automatically at login", "登入時自動啟動"),
            draft.common.autostart,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.common.autostart = !this.draft.common.autostart;
                this.mark_dirty(cx);
            }),
        ));

        // ---- Updates（原版 Flip 版面此區為 Collapsed；此處顯示以便編輯設定）----
        col = col.child(self.heading(tr(&lang, "Software Update", "軟體更新")));
        col = col.child(self.note(tr(
            &lang,
            "Updates can fix errors or add new features. Installing all updates is recommended.",
            "更新可修正錯誤或加入新功能，建議安裝所有更新。",
        )));
        col = col.child(self.checkbox(
            "check-updates",
            tr(&lang, "Check for updates", "檢查更新"),
            draft.common.check_for_updates,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.common.check_for_updates = !this.draft.common.check_for_updates;
                this.mark_dirty(cx);
            }),
        ));
        col = col.child(self.checkbox(
            "silent-update",
            tr(&lang, "Install updates automatically", "自動安裝更新"),
            draft.common.silent_update,
            draft.common.check_for_updates,
            cx.listener(|this, _event, _window, cx| {
                if this.draft.common.check_for_updates {
                    this.draft.common.silent_update = !this.draft.common.silent_update;
                    this.mark_dirty(cx);
                }
            }),
        ));
        col = col.child(self.slider_row(
            cx,
            "update-freq-slider",
            tr(&lang, "Check for updates every:", "檢查更新頻率："),
            format!("{} min.", draft.common.update_interval.round() as i64),
            tr(&lang, "More often", "較頻繁"),
            tr(&lang, "Less often", "較不頻繁"),
            draft.common.update_interval,
            30.0,
            300.0,
            15.0,
            draft.common.check_for_updates,
            |settings, value| settings.common.update_interval = value,
        ));
        col = col.child(div().mt_2().child(self.button(
            "check-now",
            tr(&lang, "Check now", "立即檢查"),
            true,
            cx.listener(|this, _event, _window, cx| {
                this.status_message = tr(
                    &this.draft.common.language,
                    "No update server is available yet, so updates cannot be checked.",
                    "尚未提供更新伺服器，無法檢查更新。",
                )
                .to_string();
                cx.notify();
            }),
        )));

        // ---- Language ----
        col = col.child(self.heading(tr(&lang, "Language", "語言")));
        let language_label = LANGUAGES
            .iter()
            .find(|(code, _)| *code == draft.common.language)
            .map(|(_, label)| label.to_string())
            .unwrap_or_else(|| draft.common.language.clone());
        col = col.child(
            self.dropdown(
                cx,
                Dropdown::Language,
                language_label,
                LANGUAGES
                    .iter()
                    .map(|(code, label)| (code.to_string(), label.to_string()))
                    .collect(),
                true,
                |settings, value| settings.common.language = value.to_string(),
            ),
        );
        col = col.child(self.note(tr(
            &lang,
            "Interface language applies immediately; weather captions after applying.",
            "介面語言即時切換；天氣文字於套用後更新。",
        )));
        col
    }

    fn weather_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let draft = self.draft.clone();
        let lang = draft.common.language.clone();
        let theme = self.theme();
        let mut col = div().flex().flex_col();
        col = col.child(self.heading(tr(&lang, "Location", "位置")));
        col = col.child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .child(self.input_frame(Input::new(&self.search_input))),
                )
                .child(self.button(
                    "search-button",
                    if self.searching {
                        "…"
                    } else {
                        tr(&lang, "Search", "搜尋")
                    },
                    !self.searching,
                    cx.listener(|this, _event, _window, cx| {
                        this.start_search(cx);
                    }),
                )),
        );
        if let Some(code) = &draft.location_code {
            col = col.child(self.note(if htchome_ui::settings_ui::is_zh(&lang) {
                format!("目前地點代碼：{code}")
            } else {
                format!("Current location code: {code}")
            }));
        }
        // 覆寫位置名稱（使用者新增）：非空時資訊列地點顯示改用
        // 此名稱，天氣資料仍以選取位置抓取；留空顯示地區名稱。
        col = col.child(self.heading(tr(&lang, "Override location name", "覆寫位置名稱")));
        col = col.child(self.input_frame(Input::new(&self.override_name_input)));
        col = col.child(self.note(tr(
            &lang,
            "Replaces the displayed location name only; weather data still uses the selected location. Leave empty to show the selected location name.",
            "僅取代顯示的地區名稱，天氣資料仍以選取位置抓取；留空則顯示選取的地區名稱。",
        )));
        if !self.search_status.is_empty() {
            col = col.child(self.note(self.search_status.clone()));
        }
        // 搜尋結果清單錨點（高度 0、每幀捕捉 bounds）：結果以
        // overlay 展開（同下拉選單），不被捲動容器底部裁切、
        // 空間不足向上展開；點選後清單消失。
        {
            let cell = self.search_anchor_bounds.clone();
            col = col.child(
                div().relative().w_full().h(px(0.0)).child(
                    canvas(
                        move |bounds, _window, _cx| cell.set(Some(bounds)),
                        |_bounds, _state, _window, _cx| {},
                    )
                    .absolute()
                    .inset_0(),
                ),
            );
        }
        if !self.search_results.is_empty() {
            let mut list = div()
                .id("search-results")
                .max_h(px(220.0))
                .overflow_y_scroll()
                .on_scroll(|_event, _window, cx| cx.stop_propagation())
                .border_1()
                .border_color(self.theme().border)
                .rounded(px(4.0))
                .bg(self.theme().popover_bg());
            for (index, location) in self.search_results.iter().enumerate() {
                let selected = draft.location_code.as_deref() == Some(location.code.as_str());
                list = list.child(
                    div()
                        .id(("search-result", index))
                        .flex()
                        .justify_between()
                        .items_center()
                        .px_2()
                        .py_1()
                        .cursor_pointer()
                        .bg(if selected {
                            self.theme().selection_bg
                        } else {
                            self.theme().card_bg
                        })
                        .hover(|style| style.bg(theme.selection_bg))
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            if let Some(location) = this.search_results.get(index).cloned() {
                                this.draft.location_code = Some(location.code.clone());
                                let city = location.city.clone();
                                this.search_input.update(cx, |state, cx| {
                                    state.set_value(city, window, cx);
                                });
                                this.search_results.clear();
                                this.search_status = if htchome_ui::settings_ui::is_zh(
                                    &this.draft.common.language,
                                ) {
                                    format!(
                                        "已選擇 {}（{}），按「套用」套用。",
                                        location.city, location.country
                                    )
                                } else {
                                    format!(
                                        "Selected {} ({}). Click Apply.",
                                        location.city, location.country
                                    )
                                };
                                this.mark_dirty(cx);
                            }
                        }))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_color(self.theme().secondary)
                                        .child(location.country.clone()),
                                )
                                .child(div().ml_2().child(location.city.clone())),
                        )
                        .child(
                            location
                                .temperature
                                .map(|t| format!("{t}°"))
                                .unwrap_or_default(),
                        ),
                );
            }
            col = col.child(match self.search_anchor_bounds.get() {
                Some(bounds) => Self::popover_list(bounds, list.w(bounds.size.width)),
                None => list.into_any_element(),
            });
        }
        col = col.child(self.note(tr(
            &lang,
            "If you can't find your location, choose another weather provider and search again.",
            "若找不到地點，請改選其他天氣供應商後再搜尋。",
        )));

        col = col.child(self.heading(tr(&lang, "Appearance", "外觀")));
        col = col.child(self.checkbox(
            "show-weather",
            tr(&lang, "Show weather", "顯示天氣"),
            draft.show_weather,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.show_weather = !this.draft.show_weather;
                this.mark_dirty(cx);
            }),
        ));
        col = col.child(self.checkbox(
            "show-weather-animation",
            tr(&lang, "Show weather animation", "顯示天氣動畫"),
            draft.show_weather_animation,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.show_weather_animation = !this.draft.show_weather_animation;
                this.mark_dirty(cx);
            }),
        ));
        col = col.child(self.checkbox(
            "play-sounds",
            tr(
                &lang,
                "Play sounds when weather changes",
                "天氣變化時播放音效",
            ),
            draft.enable_sounds,
            true,
            cx.listener(|this, _event, _window, cx| {
                this.draft.enable_sounds = !this.draft.enable_sounds;
                this.mark_dirty(cx);
            }),
        ));
        col = col.child(self.checkbox(
            "show-high-low",
            tr(&lang, "Show high and low temperature", "顯示最高與最低溫度"),
            draft.show_high_low,
            draft.show_weather,
            cx.listener(|this, _event, _window, cx| {
                if this.draft.show_weather {
                    this.draft.show_high_low = !this.draft.show_high_low;
                    this.mark_dirty(cx);
                }
            }),
        ));
        col = col.child(self.checkbox(
            "show-feels-like",
            tr(
                &lang,
                "Show feels-like temperature instead of actual",
                "顯示體感溫度而非實際溫度",
            ),
            draft.show_feels_like,
            draft.show_weather,
            cx.listener(|this, _event, _window, cx| {
                if this.draft.show_weather {
                    this.draft.show_feels_like = !this.draft.show_feels_like;
                    this.mark_dirty(cx);
                }
            }),
        ));
        // 原版此 checkbox 在 FlipClockOptions 為 Collapsed（預報由右鍵選單切換）；
        // 此處顯示以便編輯，行為相同。
        col = col.child(self.checkbox(
            "show-forecast",
            tr(&lang, "Show 4-day forecast", "顯示 4 天預報"),
            draft.show_forecast,
            draft.show_weather,
            cx.listener(|this, _event, _window, cx| {
                if this.draft.show_weather {
                    this.draft.show_forecast = !this.draft.show_forecast;
                    this.mark_dirty(cx);
                }
            }),
        ));
        let additional = draft.show_wind_speed || draft.show_humidity;
        col = col.child(self.checkbox(
            "show-additional",
            tr(&lang, "Show additional information", "顯示附加資訊"),
            additional,
            draft.show_weather,
            cx.listener(|this, _event, _window, cx| {
                if this.draft.show_weather {
                    if this.draft.show_wind_speed || this.draft.show_humidity {
                        this.draft.show_wind_speed = false;
                        this.draft.show_humidity = false;
                    } else {
                        this.draft.show_wind_speed = true;
                    }
                    this.mark_dirty(cx);
                }
            }),
        ));
        col = col.child(
            div()
                .flex()
                .gap_4()
                .ml_4()
                .mt_1()
                .child(self.radio(
                    "show-wind-speed",
                    tr(&lang, "Wind speed", "風速"),
                    draft.show_wind_speed,
                    additional,
                    cx.listener(|this, _event, _window, cx| {
                        if this.draft.show_wind_speed || this.draft.show_humidity {
                            this.draft.show_wind_speed = true;
                            this.draft.show_humidity = false;
                            this.mark_dirty(cx);
                        }
                    }),
                ))
                .child(self.radio(
                    "show-humidity",
                    tr(&lang, "Humidity", "濕度"),
                    draft.show_humidity,
                    additional,
                    cx.listener(|this, _event, _window, cx| {
                        if this.draft.show_wind_speed || this.draft.show_humidity {
                            this.draft.show_humidity = true;
                            this.draft.show_wind_speed = false;
                            this.mark_dirty(cx);
                        }
                    }),
                )),
        );

        col = col.child(self.heading(tr(&lang, "Data", "資料")));
        col = col.child(div().mt_1().px_1().text_size(px(13.0)).child(tr(
            &lang,
            "Weather provider:",
            "天氣供應商：",
        )));
        col = col.child(
            self.dropdown(
                cx,
                Dropdown::Provider,
                draft.provider.clone(),
                PROVIDERS
                    .iter()
                    .map(|name| (name.to_string(), name.to_string()))
                    .collect(),
                true,
                |settings, value| settings.provider = value.to_string(),
            ),
        );
        col = col.child(self.note(tr(
            &lang,
            "Weather providers get data from different internet sources; available locations and data may differ.",
            "天氣供應商從不同的網路來源取得資料，可用地點與資料內容可能不同。",
        )));
        col = col.child(self.slider_row(
            cx,
            "weather-interval-slider",
            tr(&lang, "Weather refresh interval:", "天氣更新間隔："),
            format!("{} min.", draft.refresh_interval.round() as i64),
            tr(&lang, "Less often", "較不頻繁"),
            tr(&lang, "More often", "較頻繁"),
            draft.refresh_interval,
            20.0,
            90.0,
            5.0,
            true,
            |settings, value| settings.refresh_interval = value,
        ));

        col = col.child(self.heading(tr(&lang, "Units", "單位")));
        col = col.child(div().mt_1().px_1().text_size(px(13.0)).child(tr(
            &lang,
            "Temperature unit:",
            "溫度單位：",
        )));
        col = col.child(
            div()
                .flex()
                .gap_4()
                .ml_4()
                .mt_1()
                .child(self.radio(
                    "temp-fahrenheit",
                    tr(&lang, "Fahrenheit (°F)", "華氏 (°F)"),
                    draft.temp_scale == TemperatureScale::Fahrenheit,
                    true,
                    cx.listener(|this, _event, _window, cx| {
                        this.draft.temp_scale = TemperatureScale::Fahrenheit;
                        this.mark_dirty(cx);
                    }),
                ))
                .child(self.radio(
                    "temp-celsius",
                    tr(&lang, "Celsius (°C)", "攝氏 (°C)"),
                    draft.temp_scale == TemperatureScale::Celsius,
                    true,
                    cx.listener(|this, _event, _window, cx| {
                        this.draft.temp_scale = TemperatureScale::Celsius;
                        this.mark_dirty(cx);
                    }),
                )),
        );
        col = col.child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
            &lang,
            "Wind speed unit:",
            "風速單位：",
        )));
        col = col.child(
            div()
                .flex()
                .gap_4()
                .ml_4()
                .mt_1()
                .child(self.radio(
                    "wind-mph",
                    tr(&lang, "Miles per hour (mph)", "英里/小時 (mph)"),
                    draft.wind_speed_scale == WindSpeedScale::Mph,
                    true,
                    cx.listener(|this, _event, _window, cx| {
                        this.draft.wind_speed_scale = WindSpeedScale::Mph;
                        this.mark_dirty(cx);
                    }),
                ))
                .child(self.radio(
                    "wind-kmh",
                    tr(&lang, "Kilometers per hour (km/h)", "公里/小時 (km/h)"),
                    draft.wind_speed_scale == WindSpeedScale::Kmh,
                    true,
                    cx.listener(|this, _event, _window, cx| {
                        this.draft.wind_speed_scale = WindSpeedScale::Kmh;
                        this.mark_dirty(cx);
                    }),
                ))
                .child(self.radio(
                    "wind-ms",
                    tr(&lang, "Meters per second (m/s)", "公尺/秒 (m/s)"),
                    draft.wind_speed_scale == WindSpeedScale::Ms,
                    true,
                    cx.listener(|this, _event, _window, cx| {
                        this.draft.wind_speed_scale = WindSpeedScale::Ms;
                        this.mark_dirty(cx);
                    }),
                )),
        );
        col
    }

    fn style_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.draft.common.language.clone();
        let theme = self.theme();
        let mut grid = div().flex().flex_wrap().gap_2().mt_2();
        for (index, style) in ALL_STYLES.iter().enumerate() {
            let style = *style;
            let selected = self.draft.style == style;
            grid = grid.child(
                div()
                    .id(("style-item", index))
                    .w(px(150.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .p_2()
                    .rounded(px(6.0))
                    .border_2()
                    .border_color(if selected {
                        self.theme().accent
                    } else {
                        rgba(0x00000000)
                    })
                    .bg(if selected {
                        self.theme().selection_bg
                    } else {
                        self.theme().card_bg
                    })
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.selection_bg))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.draft.style = style;
                        this.mark_dirty(cx);
                    }))
                    .child(
                        img(Arc::new(Image::from_bytes(
                            ImageFormat::Png,
                            style_preview_bytes(style).to_vec(),
                        )))
                        .w(px(134.0))
                        .h(px(96.0))
                        .object_fit(ObjectFit::Contain),
                    )
                    .child(div().text_sm().child(style_label(style))),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(self.heading(tr(&lang, "Widget style", "Widget 樣式")))
            .child(grid)
            .child(self.note(tr(
                &lang,
                "Changing the style restarts the widget when you apply.",
                "變更樣式後，套用時會自動重新啟動 Widget。",
            )))
    }

    fn extras_tab(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.draft.common.language.clone();
        let mut col = div()
            .flex()
            .flex_col()
            .child(self.heading(tr(&lang, "HTC Home Extras", "HTC Home 附加元件")))
            .child(self.note(tr(
                &lang,
                "Extras are additional components that extend widget functionality.",
                "附加元件是擴充 Widget 功能的額外元件。",
            )))
            .child(div().mt_2().px_1().text_size(px(13.0)).child(tr(
                &lang,
                "Installed extras:",
                "已安裝的附加元件：",
            )));
        let mut list = div()
            .id("extras-list")
            .mt_1()
            .border_1()
            .border_color(self.theme().border)
            .child(
                div()
                    .flex()
                    .px_2()
                    .py_1()
                    .bg(self.theme().control_bg)
                    .text_sm()
                    .child(div().flex_1().child(tr(&lang, "Title", "名稱")))
                    .child(div().w(px(140.0)).child(tr(&lang, "Developer", "開發者")))
                    .child(div().w(px(80.0)).child(tr(&lang, "Version", "版本"))),
            );
        if self.extras.is_empty() {
            list = list.child(
                div()
                    .px_2()
                    .py_2()
                    .text_color(self.theme().secondary)
                    .child(tr(
                        &lang,
                        "(No extras installed)",
                        "（尚未安裝任何附加元件）",
                    )),
            );
        }
        for (index, extra) in self.extras.iter().enumerate() {
            let selected = self.extras_selected == Some(index);
            list = list.child(
                div()
                    .id(("extra-item", index))
                    .flex()
                    .px_2()
                    .py_1()
                    .cursor_pointer()
                    .bg(if selected {
                        self.theme().selection_bg
                    } else {
                        self.theme().card_bg
                    })
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.extras_selected = Some(index);
                        this.extras_confirm_delete = false;
                        cx.notify();
                    }))
                    .child(div().flex_1().child(extra.title.clone()))
                    .child(div().w(px(140.0)).child(extra.developer.clone()))
                    .child(div().w(px(80.0)).child(extra.version.clone())),
            );
        }
        col = col.child(list);
        let can_delete = self
            .extras_selected
            .and_then(|index| self.extras.get(index))
            .is_some_and(|extra| extra.removable);
        col = col.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .mt_2()
                .child(self.button(
                    "install-extra",
                    tr(&lang, "Install…", "安裝⋯"),
                    true,
                    cx.listener(|this, _event, _window, cx| {
                        this.install_extra(cx);
                    }),
                ))
                .child(self.button(
                    "delete-extra",
                    if self.extras_confirm_delete {
                        tr(&lang, "Delete?", "確定刪除？")
                    } else {
                        tr(&lang, "Delete", "刪除")
                    },
                    can_delete,
                    cx.listener(|this, _event, _window, cx| {
                        if !this.extras_confirm_delete {
                            this.extras_confirm_delete = true;
                            cx.notify();
                            return;
                        }
                        if let Some(extra) = this
                            .extras_selected
                            .and_then(|index| this.extras.get(index).cloned())
                        {
                            match std::fs::remove_file(&extra.path) {
                                Ok(()) => {
                                    this.status_message = if htchome_ui::settings_ui::is_zh(
                                        &this.draft.common.language,
                                    ) {
                                        format!("已刪除附加元件：{}", extra.title)
                                    } else {
                                        format!("Deleted extra: {}", extra.title)
                                    };
                                }
                                Err(error) => {
                                    this.status_message = if htchome_ui::settings_ui::is_zh(
                                        &this.draft.common.language,
                                    ) {
                                        format!("刪除失敗：{error}")
                                    } else {
                                        format!("Delete failed: {error}")
                                    };
                                }
                            }
                            this.extras = scan_extras();
                            this.extras_selected = None;
                            this.extras_confirm_delete = false;
                        }
                        cx.notify();
                    }),
                )),
        );
        col = col.child(self.heading(tr(&lang, "Installed updates", "已安裝的更新")));
        col = col.child(self.note(tr(
            &lang,
            "No update packages installed.",
            "尚無已安裝的更新套件。",
        )));
        col
    }

    fn install_extra(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Install HTC Home Package (.hhpack)".into()),
        });
        cx.spawn(async move |this, cx| {
            let paths = prompt.await;
            let _ = this.update(cx, |this, cx| {
                match paths {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            this.status_message = install_hhpack(path);
                            this.extras = scan_extras();
                        }
                    }
                    Ok(Ok(None)) | Err(_) => {}
                    Ok(Err(error)) => {
                        this.status_message = format!("開啟檔案選擇失敗：{error}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn about_tab(&mut self, _cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.draft.common.language.clone();
        let version = env!("CARGO_PKG_VERSION");
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(self.heading(tr(&lang, "About this widget", "關於此 Widget")))
            .child(div().mt_2().px_1().text_size(px(13.0)).child(tr(&lang, "Clock Widget for HTC Home 3", "HTC Home 3 時鐘 Widget")))
            .child(div().px_1().text_size(px(13.0)).child(if htchome_ui::settings_ui::is_zh(&lang) { format!("版本 {version}（Rust + GPUI 重寫）") } else { format!("Version {version} (Rust + GPUI rewrite)") }))
            .child(div().px_1().text_size(px(13.0)).child("Copyright © Stealth 2011 – 2025"))
            .child(self.note(tr(
                &lang,
                "This software is protected by copyright law and distributed under Apache License 2.0.",
                "本軟體受著作權法保護，依 Apache License 2.0 散布。",
            )))
            .child(self.heading(tr(&lang, "About HTC Home", "關於 HTC Home")))
            .child(div().mt_2().px_1().text_size(px(13.0)).child("HTC Home"))
            .child(div().px_1().text_size(px(13.0)).child(if htchome_ui::settings_ui::is_zh(&lang) { format!("版本 {version}") } else { format!("Version {version}") }))
            .child(div().px_1().text_size(px(13.0)).child("Copyright © Stealth 2011 – 2025"))
            .child(self.note(tr(
                &lang,
                "This software is protected by copyright law and distributed under Apache License 2.0.",
                "本軟體受著作權法保護，依 Apache License 2.0 散布。",
            )))
            .child(self.note(tr(
                &lang,
                "HTC Home is a set of widgets in HTC Sense style. \"HTC\" and \"HTC Sense\" are registered trademarks of HTC Corporation. HTC Home and htchome.org are not affiliated with HTC Corporation.",
                "HTC Home 是一套 HTC Sense 風格的 Widget。「HTC」與「HTC Sense」為 HTC Corporation 的註冊商標。HTC Home 與 htchome.org 與 HTC Corporation 無關。",
            )))
            .child(
                div()
                    .id("site-link")
                    .mt_3()
                    .flex()
                    .justify_end()
                    .text_color(self.theme().accent)
                    .cursor_pointer()
                    .hover(|style| style.text_color(self.theme().accent))
                    .on_click(|_event, _window, _cx| {
                        open_url("https://github.com/artemshuba/htchome");
                    })
                    .child("https://github.com/artemshuba/htchome"),
            )
            .child(self.note(if htchome_ui::settings_ui::is_zh(&lang) {
                format!(
                    "設定檔：{}",
                    breakable_path(&self.shared.read(_cx).config.describe())
                )
            } else {
                format!(
                    "Settings file: {}",
                    breakable_path(&self.shared.read(_cx).config.describe())
                )
            }))
    }
}

/// 長路徑斷行：在路徑分隔符後插入 zero-width space，讓 GPUI
/// 文字排版能在內容區寬度內換行，不穿出視窗右緣。
fn breakable_path(path: &str) -> String {
    path.replace('\\', "\\\u{200b}").replace('/', "/\u{200b}")
}

/// 安裝 .hhpack（原版 PackageManager 解壓至程式目錄；Rust 版解壓至
/// 使用者 Extras 目錄，macOS 以 unzip、Windows 以 tar.exe 執行）。
fn install_hhpack(path: &std::path::Path) -> String {
    if path.extension().is_none_or(|ext| ext != "hhpack") {
        return "僅支援 .hhpack 套件。".to_string();
    }
    let Some(dest) = extras_dir() else {
        return "找不到使用者目錄。".to_string();
    };
    if let Err(error) = std::fs::create_dir_all(&dest) {
        return format!("建立 Extras 目錄失敗：{error}");
    }
    #[cfg(target_os = "windows")]
    let output = crate::platform::no_window(&mut std::process::Command::new("tar"))
        .arg("-xf")
        .arg(path)
        .arg("-C")
        .arg(&dest)
        .output();
    #[cfg(not(target_os = "windows"))]
    let output = std::process::Command::new("/usr/bin/unzip")
        .args(["-o", "-q"])
        .arg(path)
        .arg("-d")
        .arg(&dest)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            format!("已安裝套件：{}", path.display())
        }
        Ok(output) => format!(
            "解壓失敗：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => format!("執行解壓工具失敗：{error}"),
    }
}

impl Render for OptionsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.dark = matches!(
            window.appearance(),
            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
        );
        let theme = self.theme();
        let lang = self.draft.common.language.clone();
        window.set_window_title(self.tab.label(&lang));
        // 原版 FlipClockNoWeather 開啟 FlipClockOptions 但 Weather 分類隱藏。
        let tabs: &[Tab] = match (self.kind, self.draft.style) {
            (OptionsKind::Flip, ClockStyle::FlipClockNoWeather) => {
                &[Tab::General, Tab::Style, Tab::Extras, Tab::About]
            }
            (OptionsKind::Flip, _) => &[
                Tab::General,
                Tab::Weather,
                Tab::Style,
                Tab::Extras,
                Tab::About,
            ],
            _ => &[Tab::General, Tab::Style, Tab::Extras, Tab::About],
        };
        // 左側邊欄：macOS 系統設定式（毛玻璃底、頂部留白避開紅綠燈）；
        // Windows 為 WinUI3 NavigationView（頂部搜尋框過濾分類）。
        let nav_query = if IS_WINDOWS {
            self.nav_search_input.read(cx).value().to_string()
        } else {
            String::new()
        };
        let mut sidebar = div()
            .w(px(if IS_WINDOWS { 260.0 } else { 210.0 }))
            .flex()
            .flex_col()
            .gap_1()
            .px_3()
            .pt(px(if IS_WINDOWS { 16.0 } else { 52.0 }))
            .pb_3()
            .bg(theme.sidebar_bg)
            .when(!IS_WINDOWS, |sidebar| {
                sidebar.border_r_1().border_color(theme.border)
            })
            .child(
                div()
                    .px_2()
                    .pb_2()
                    .text_size(px(15.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(tr(&lang, "HTC Home Settings", "HTC Home 設定")),
            )
            .when(IS_WINDOWS, |sidebar| {
                sidebar.child(
                    div()
                        .mb_2()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.control_bg)
                        .px_2()
                        .py_1()
                        .child(Input::new(&self.nav_search_input)),
                )
            });
        for tab in tabs.iter().filter(|tab| {
            nav_query.is_empty()
                || tab
                    .label(&lang)
                    .to_lowercase()
                    .contains(&nav_query.to_lowercase())
        }) {
            let tab = *tab;
            let (icon, icon_bg) = tab.icon();
            sidebar = sidebar.child(
                sidebar_item(theme, icon, icon_bg, tab.label(&lang), self.tab == tab)
                    .id(("options-tab", tab as usize))
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.tab = tab;
                        this.open_dropdown = None;
                        cx.notify();
                    })),
            );
        }

        let content: gpui::AnyElement = match self.tab {
            Tab::General => self.general_tab(cx).into_any_element(),
            Tab::Weather => self.weather_tab(cx).into_any_element(),
            Tab::Style => self.style_tab(cx).into_any_element(),
            Tab::Extras => self.extras_tab(cx).into_any_element(),
            Tab::About => self.about_tab(cx).into_any_element(),
        };

        let ok_button = self
            .button_styled(
                "options-ok",
                if IS_WINDOWS {
                    tr(&lang, "OK", "確定")
                } else {
                    tr(&lang, "OK", "好")
                },
                true,
                IS_WINDOWS,
                cx.listener(|this, _event, window, cx| {
                    if this.dirty {
                        this.apply(window, cx);
                    }
                    this.close(window, cx);
                }),
            )
            .into_any_element();
        let cancel_button = self
            .button(
                "options-cancel",
                tr(&lang, "Cancel", "取消"),
                true,
                cx.listener(|this, _event, window, cx| {
                    this.close(window, cx);
                }),
            )
            .into_any_element();
        let apply_button = self
            .button(
                "options-apply",
                tr(&lang, "Apply", "套用"),
                self.dirty,
                cx.listener(|this, _event, window, cx| {
                    if this.dirty {
                        this.apply(window, cx);
                    }
                }),
            )
            .into_any_element();
        let footer_buttons: Vec<gpui::AnyElement> = if IS_WINDOWS {
            vec![ok_button, cancel_button, apply_button]
        } else {
            vec![cancel_button, apply_button, ok_button]
        };

        // 右側內容：分類標題 + 可捲動分組卡片 + 浮動 Liquid Glass 按鈕列
        // （保留原版 OK/Cancel/Apply 語意）。
        let main = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.content_bg)
            .child(
                div()
                    .px_5()
                    .pt(px(if IS_WINDOWS { 24.0 } else { 44.0 }))
                    .pb_1()
                    .text_size(px(if IS_WINDOWS { 28.0 } else { 22.0 }))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(self.tab.label(&lang)),
            )
            .child(
                div()
                    .id("options-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    // 頁面捲動時關閉展開中的下拉（overlay 定位於視窗
                    // 座標，捲動後會與按鈕脫節）；清單內部捲動已
                    // stop_propagation，不會誤關。
                    .on_scroll(cx.listener(|this, _event, _window, cx| {
                        if this.open_dropdown.is_some() {
                            this.open_dropdown = None;
                            cx.notify();
                        }
                    }))
                    .px_5()
                    .pb_3()
                    .child(div().w_full().min_w_0().child(content)),
            )
            .child(
                div()
                    .mx_4()
                    .mb_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(if IS_WINDOWS { 8.0 } else { 999.0 }))
                    .border_1()
                    .border_color(theme.border)
                    .bg(if IS_WINDOWS {
                        theme.card_bg
                    } else {
                        theme.sidebar_bg
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.0))
                            .text_color(theme.secondary)
                            .child(self.status_message.clone()),
                    )
                    // 按鈕順序/用語：Windows 為確定/取消/套用
                    // （確定為強調預設鈕，右下對齊）；macOS 維持
                    // 取消/套用/好。語意兩平台相同。
                    .children(footer_buttons),
            );

        div()
            .size_full()
            .flex()
            .text_color(theme.text)
            // 設定視窗一律 App 預設字體鏈（見 htchome-ui
            // default_font），不套用自訂字型；自訂字型只套用
            // 時鐘資訊文字（info_font），下拉選項另有預覽樣本。
            .font(default_font(&lang, ""))
            .child(sidebar)
            .child(main)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotnet_date_formats() {
        // 2026-12-17 為星期四。
        let date = NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        assert_eq!(format_dotnet_date("M/d/yyyy", date, "en-US"), "12/17/2026");
        assert_eq!(format_dotnet_date("d/M/yyyy", date, "en-US"), "17/12/2026");
        assert_eq!(format_dotnet_date("yyyy/M/d", date, "en-US"), "2026/12/17");
        assert_eq!(
            format_dotnet_date("ddd, MMM d", date, "en-US"),
            "Thu, Dec 17"
        );
        assert_eq!(
            format_dotnet_date("ddd, d MMMM", date, "en-US"),
            "Thu, 17 December"
        );
        assert_eq!(
            format_dotnet_date("dddd, d MMMM", date, "zh-TW"),
            "星期四, 17 12月"
        );
        // 使用者要求的新增格式（原版沒有）：月/日不補零。
        assert!(DATE_FORMATS.contains(&"M月d日, ddd"));
        assert_eq!(
            format_dotnet_date("M月d日, ddd", date, "zh-TW"),
            "12月17日, 週四"
        );
        // 2026-01-05 為星期一。
        let jan5 = NaiveDate::from_ymd_opt(2026, 1, 5).unwrap();
        assert_eq!(
            format_dotnet_date("M月d日, ddd", jan5, "zh-TW"),
            "1月5日, 週一"
        );
    }
}
