//! 共通行為與 macOS 平台整合（對應原版 `App.xaml.cs` + 各主視窗共通邏輯）。
//!
//! 涵蓋：
//! - [`SharedState`]：主視窗 / Options / 選單共用的設定狀態（GPUI entity）。
//!   各樣式 view 整合方式：view 持有 `Entity<SharedState>`，
//!   render 時讀 `shared.read(cx).settings`，並以 `cx.observe_in(&shared, ...)`
//!   在設定變更時重繪 / 套用視窗行為；天氣動畫線以
//!   `shared.read(cx).demo`（[`DemoRequest`]，含 generation）接收 Demo 觸發。
//! - `-c` 自訂 config（原版 `App.xaml.cs`：`-c`/`/c` + `*.config` 路徑）。
//! - 永遠置頂 / Pin / 透明度 / 無邊框：GPUI 無對應 API，經 raw-window-handle
//!   取得 NSView 後以 objc2 操作 NSWindow（macOS）；Windows 見
//!   `platform::windows`（Win32 FFI：系統匣、原生選單、置頂/Pin/透明度）。
//! - 開機啟動：LaunchAgent plist（原版為 Windows 登錄 Run 機碼）。
//! - Menu bar status item（原版 tray icon + 選單：Close、Widgets 子選單）。
//!
//! 與原版的刻意差異（macOS 等效設計，見回報）：
//! - Pin 原版僅禁止拖曳；macOS 版另加所有 Space 顯示、
//!   Exposé 不移動），TopMost 開啟時層級以 TopMost 為準。
//! - ShowTaskbarIcon（`!UseTrayIcon`）對應 Dock 圖示顯示/隱藏
//!   （NSApplication activation policy Regular/Accessory）。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{AnyWindowHandle, Size, Window, px, size};
use htchome_core::settings::{self, ClockSettings, ClockStyle};

/// Demo 子選單項目（原版 FlipClock/Modern/Wide/Sense4 右鍵選單 Demo）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoKind {
    Clouds,
    Lightning,
    Snow,
    Rain,
}

impl DemoKind {
    pub const ALL: [DemoKind; 4] = [
        DemoKind::Clouds,
        DemoKind::Lightning,
        DemoKind::Snow,
        DemoKind::Rain,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DemoKind::Clouds => "Clouds",
            DemoKind::Lightning => "Lightning",
            DemoKind::Snow => "Snow",
            DemoKind::Rain => "Rain",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "clouds" | "cloud" => Some(DemoKind::Clouds),
            "lightning" => Some(DemoKind::Lightning),
            "snow" => Some(DemoKind::Snow),
            "rain" => Some(DemoKind::Rain),
            _ => None,
        }
    }
}

/// Demo 觸發介面：選單點選後寫入 [`SharedState::demo`]，generation 遞增，
/// 天氣動畫 view 觀察 SharedState 變更、比對 generation 判斷是否為新觸發
/// （原版 Snow handler 本身為空實作，僅 Clouds/Lightning/Rain 有動畫）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoRequest {
    pub kind: DemoKind,
    pub generation: u64,
}

/// 依目前樣式開啟的 Options 視窗種類（原版三個 Options 視窗）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionsKind {
    /// FlipClockOptions：General / Weather / Style / Extras / About。
    Flip,
    /// AnalogClockOptions：General（含時鐘名稱）/ Style / Extras / About。
    Analog,
    /// DualClockOptions：General（雙時區/雙名稱）/ Style / Extras / About。
    Dual,
}

pub fn options_kind(style: ClockStyle) -> OptionsKind {
    match style {
        ClockStyle::AnalogClockBig | ClockStyle::AnalogClockSmall => OptionsKind::Analog,
        ClockStyle::DualClock => OptionsKind::Dual,
        _ => OptionsKind::Flip,
    }
}

/// 樣式顯示名稱（Options 樣式選擇與佔位畫面用；原版以預覽圖呈現、無文字標籤）。
pub fn style_label(style: ClockStyle) -> &'static str {
    match style {
        ClockStyle::FlipClock => "FlipClock",
        ClockStyle::AnalogClockBig => "AnalogClockBig",
        ClockStyle::AnalogClockSmall => "AnalogClockSmall",
        ClockStyle::DualClock => "DualClock",
        ClockStyle::ModernFlipClock => "ModernFlipClock",
        ClockStyle::WideFlipClock => "WideFlipClock",
        ClockStyle::FlipClockNoWeather => "FlipClockNoWeather",
        ClockStyle::Sense4FlipClock => "Sense4FlipClock",
        ClockStyle::Sense4WideFlipClock => "Sense4WideFlipClock",
        ClockStyle::GlassFlipClock => "GlassFlipClock",
        ClockStyle::GlassWideFlipClock => "GlassWideFlipClock",
        ClockStyle::HyperGlassFlipClock => "HyperGlassFlipClock",
        ClockStyle::HyperGlassWideFlipClock => "HyperGlassWideFlipClock",
    }
}

pub const ALL_STYLES: [ClockStyle; 13] = [
    ClockStyle::Sense4FlipClock,
    ClockStyle::Sense4WideFlipClock,
    ClockStyle::GlassFlipClock,
    ClockStyle::GlassWideFlipClock,
    ClockStyle::HyperGlassFlipClock,
    ClockStyle::HyperGlassWideFlipClock,
    ClockStyle::FlipClock,
    ClockStyle::FlipClockNoWeather,
    ClockStyle::ModernFlipClock,
    ClockStyle::WideFlipClock,
    ClockStyle::AnalogClockBig,
    ClockStyle::AnalogClockSmall,
    ClockStyle::DualClock,
];

/// 是否為含天氣的樣式（原版此四種才建立 WeatherProviderManager、
/// 右鍵選單才有 Demo/Refresh/ShowForecast）。
pub fn style_has_weather(style: ClockStyle) -> bool {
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

/// HyperGlass 效果不透明度（百分比 0..=100，預設 100 = 現況
/// 全強度）。設定欄位/UI 由協調者整合：設定變更時呼叫
/// [`set_hyperglass_effect_opacity_percent`] 寫入，平台層
/// （Windows rf-glass GlassEffects.opacity、macOS 對應實作）
/// 在 sync 時讀取套用。與視窗整體 opacity（layered alpha）
/// 相乘，兩者獨立。
#[allow(dead_code)] // macOS 端接線前僅 Windows 使用
static HYPERGLASS_EFFECT_OPACITY_PERCENT: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(100);

#[allow(dead_code)] // 設定整合前尚無呼叫端
pub fn set_hyperglass_effect_opacity_percent(percent: u32) {
    HYPERGLASS_EFFECT_OPACITY_PERCENT.store(percent.min(100), std::sync::atomic::Ordering::Relaxed);
}

#[allow(dead_code)] // macOS 端接線前僅 Windows 使用
pub fn hyperglass_effect_opacity_percent() -> u32 {
    // 驗證用環境變數覆寫（無設定 UI 時在 VM 測滑桿效果）。
    if let Ok(percent) = std::env::var("HTCHOME_HYPER_OPACITY_PERCENT")
        .unwrap_or_default()
        .parse::<u32>()
    {
        return percent.min(100);
    }
    HYPERGLASS_EFFECT_OPACITY_PERCENT.load(std::sync::atomic::Ordering::Relaxed)
}

/// HyperGlass 真玻璃底版是否可用（macOS 26+ NSGlassEffectView
/// 類別存在；Windows 為 rf-glass attach 成功且引擎
/// Starting/Running）。不可用時回傳 false 走自繪 Glass
/// fallback。底版自繪與原生玻璃二擇一，避免雙層。
pub fn hyper_glass_active() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::hyper_glass_available()
    }
    #[cfg(target_os = "windows")]
    {
        windows::hyper_glass_active()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// macOS HyperGlass 同步快取鍵：底版矩形 + GPUI view 身分 +
/// 其 frame + superview flipped。GPUI `window.resize` 在 macOS
/// 為非同步（foreground executor 排程 setContentSize），切換
/// Widget Size / 預報展開時，render 可能先於實際 resize 執行：
/// 此時以舊視窗高換算的玻璃 frame 若只以矩形為快取鍵，resize
/// 完成後的 render 會 cache-hit 而永不修正，玻璃底版停留在
/// 舊高度換算的位置（預報列看似過高、內容靠上、下方空白）。
/// frame 納入鍵後，視窗尺寸一變即重新同步；view 身分納入鍵
/// 則避免重開主視窗（樣式切換）時誤用舊視窗的快取。
#[cfg(any(target_os = "macos", test))]
pub(crate) type HyperGlassSyncKey = (usize, bool, [i32; 4], Vec<(i32, i32, i32, i32, i32)>);

#[cfg(any(target_os = "macos", test))]
pub(crate) fn hyper_glass_sync_key(
    view_id: usize,
    flipped: bool,
    frame: (f64, f64, f64, f64),
    rects: &[(f32, f32, f32, f32, f32)],
) -> HyperGlassSyncKey {
    let quantize = |v: f64| (v * 100.0).round() as i32;
    (
        view_id,
        flipped,
        [
            quantize(frame.0),
            quantize(frame.1),
            quantize(frame.2),
            quantize(frame.3),
        ],
        rects
            .iter()
            .map(|r| {
                (
                    quantize(r.0 as f64),
                    quantize(r.1 as f64),
                    quantize(r.2 as f64),
                    quantize(r.3 as f64),
                    quantize(r.4 as f64),
                )
            })
            .collect(),
    )
}

/// 同步 HyperGlass 原生玻璃底版矩形（GPUI 座標：左上原點、
/// 單位 point，(x, y, w, h, corner_radius)；第一個為主面板、
/// 第二個為預報列）；空陣列移除。render 每幀呼叫且在底版
/// element 建立之前，實作端以快取避免重複原生操作，attach
/// 當幀即決定 [`hyper_glass_active`]，不出現雙層。
pub fn sync_hyper_glass(window: &Window, rects: &[(f32, f32, f32, f32, f32)]) {
    #[cfg(target_os = "macos")]
    macos::sync_hyper_glass(window, rects);
    #[cfg(target_os = "windows")]
    windows::sync_hyper_glass(window, rects);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (window, rects);
    }
}

/// 原版各主視窗尺寸（未縮放）。FlipClock 展開預報時高度 200→292（原版 280，加高修正預報溫度列裁切）、
/// Sense4 292→370（尺寸表以 [`crate::styles::style_window_size`] 為準，
/// 避免兩處定義不一致）。
pub fn style_base_size(style: ClockStyle, show_forecast: bool) -> (f32, f32) {
    crate::styles::style_window_size(style, show_forecast)
}

/// 主視窗實際尺寸 = 原版尺寸 × Scale（原版 ScaleTransform 縮放內容、
/// 視窗尺寸不變；macOS 版改為視窗與內容同步縮放，視覺等效且不留透明邊）。
pub fn style_window_size(settings: &ClockSettings) -> Size<gpui::Pixels> {
    let scale = settings::clamp_scale(settings.common.scale) as f32;
    let (w, mut h) = style_base_size(
        settings.style,
        settings.show_forecast && settings.show_weather,
    );
    // FlipClock 高度以 animation::window_height 為準（預報展開 292；
    // 收合但顯示風速/濕度附加資訊 210；否則 200；含驗證用
    // HTCHOME_FORCE_DETAILS 強制顯示）。
    if settings.style == ClockStyle::FlipClock {
        h = crate::animation::window_height(
            settings,
            settings.show_forecast,
            std::env::var_os("HTCHOME_FORCE_DETAILS").is_some(),
        );
    }
    size(px(w * scale), px(h * scale))
}

/// 命令列參數（原版 `-c`、`-noicon`；另加驗證用 `--open-options` / `--demo`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliOptions {
    /// `-c <path>` 自訂設定檔（內容為 JSON；原版為 XML `.config`）。
    pub config_path: Option<PathBuf>,
    /// 原版 `-noicon`：即使 UseTrayIcon 也不顯示 tray/status item。
    pub no_icon: bool,
    /// 啟動即開啟 Options（驗證用；亦可用環境變數 `HTCHOME_OPEN_OPTIONS=1`）。
    pub open_options: bool,
    /// 啟動即觸發 Demo（驗證用；`--demo clouds|lightning|snow|rain`）。
    pub demo: Option<DemoKind>,
}

impl CliOptions {
    pub fn parse<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let args: Vec<String> = args.into_iter().map(|a| a.as_ref().to_string()).collect();
        let mut cli = CliOptions::default();
        let mut i = 0;
        while i < args.len() {
            let arg = &args[i];
            match arg.as_str() {
                // 原版：args 含 -c 或 /c 時，取結尾為 .config 的參數為設定檔。
                // 此處同時支援 `-c <path>` 與 `-c=<path>`（path 不限副檔名）。
                "-c" | "/c" | "--config" => {
                    if let Some(next) = args.get(i + 1) {
                        cli.config_path = Some(PathBuf::from(next));
                        i += 1;
                    }
                }
                "-noicon" | "--noicon" => cli.no_icon = true,
                "--open-options" => cli.open_options = true,
                "--demo" => {
                    if let Some(next) = args.get(i + 1) {
                        cli.demo = DemoKind::parse(next);
                        i += 1;
                    }
                }
                _ => {
                    if let Some(path) = arg
                        .strip_prefix("-c=")
                        .or_else(|| arg.strip_prefix("--config="))
                    {
                        cli.config_path = Some(PathBuf::from(path));
                    } else if let Some(kind) = arg.strip_prefix("--demo=") {
                        cli.demo = DemoKind::parse(kind);
                    } else if cli.config_path.is_none()
                        && (arg.ends_with(".config") || arg.ends_with(".json"))
                        && args.iter().any(|a| a == "-c" || a == "/c")
                    {
                        // 原版寫法：`Clock.exe -c "path\Clock.config"` 以外，
                        // 亦容許 config 路徑出現在 -c 之前。
                        cli.config_path = Some(PathBuf::from(arg));
                    }
                }
            }
            i += 1;
        }
        cli
    }

    pub fn from_env_and_args() -> Self {
        let mut cli = Self::parse(std::env::args().skip(1));
        if std::env::var_os("HTCHOME_OPEN_OPTIONS").is_some_and(|v| v != "0") {
            cli.open_options = true;
        }
        if cli.demo.is_none() {
            if let Ok(kind) = std::env::var("HTCHOME_DEMO") {
                cli.demo = DemoKind::parse(&kind);
            }
        }
        cli
    }
}

/// 設定檔存取：預設走 core 的 `~/Library/Application Support/HTC Home/clock.json`；
/// `-c` 指定路徑時改讀寫該檔（JSON 內容，原子寫入）。
#[derive(Debug, Clone, Default)]
pub struct ConfigStore {
    pub path: Option<PathBuf>,
}

impl ConfigStore {
    pub fn load(&self) -> ClockSettings {
        let mut settings: ClockSettings = match &self.path {
            None => settings::load("clock"),
            Some(path) => std::fs::read_to_string(path)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default(),
        };
        // 日期格式間距調整遷移：舊版新增格式「M 月 d 日, ddd」改為
        // 數字與月/日不加空格的「M月d日, ddd」（顯示 12月17日, 週四），
        // 已存設定讀入時自動對應到新選項，下次存檔即寫回新字串。
        if settings.date_format == "M 月 d 日, ddd" {
            settings.date_format = "M月d日, ddd".to_string();
        }
        settings
    }

    pub fn save(&self, settings: &ClockSettings) -> std::io::Result<()> {
        match &self.path {
            None => settings::save("clock", settings),
            Some(path) => {
                if let Some(dir) = path.parent() {
                    if !dir.as_os_str().is_empty() {
                        std::fs::create_dir_all(dir)?;
                    }
                }
                let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
                let tmp = path.with_extension("tmp");
                std::fs::write(&tmp, text)?;
                std::fs::rename(&tmp, path)
            }
        }
    }

    /// 天氣快取檔路徑（原版 `Clock.Weather.data`）：預設與設定檔同目錄的
    /// `clock.weather.json`；`-c` 自訂 config 時改為同目錄的
    /// `<config 主檔名>.weather.json`，避免隔離 config 測試污染使用者快取。
    pub fn weather_cache_path(&self) -> PathBuf {
        match &self.path {
            None => settings::settings_path("clock.weather"),
            Some(path) => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "clock".to_string());
                path.with_file_name(format!("{stem}.weather.json"))
            }
        }
    }

    pub fn describe(&self) -> String {
        match &self.path {
            None => settings::settings_path("clock").display().to_string(),
            Some(path) => path.display().to_string(),
        }
    }
}

/// 主視窗 / Options / 選單共用狀態（GPUI entity，由 main 建立後傳入各 view）。
pub struct SharedState {
    pub settings: ClockSettings,
    pub config: ConfigStore,
    /// 天氣重新整理世代：Refresh 選單與 Options 套用時遞增，
    /// 主視窗觀察到變更即重新抓取天氣。
    pub refresh_generation: u64,
    /// 最近一次 Demo 觸發（供天氣動畫 view 消費）。
    pub demo: Option<DemoRequest>,
    demo_generation: u64,
    pub main_window: Option<AnyWindowHandle>,
    pub options_window: Option<AnyWindowHandle>,
    pub no_icon: bool,
    /// 下次開啟 Options 時要顯示的分類（系統匣 About 用；OptionsView 消費後清除）。
    pub options_tab_request: Option<&'static str>,
    /// `HTC_HOME_CLOCK_STYLE` 環境變數覆寫的啟動樣式（驗證用）：
    /// 存檔時還原為覆寫前的樣式，不寫回設定檔（使用者經選單/Options
    /// 明確切換樣式時清除覆寫，見 `clear_style_override`）。
    style_override: Option<ClockStyle>,
    persisted_style: ClockStyle,
}

impl SharedState {
    pub fn new(cli: &CliOptions) -> Self {
        let config = ConfigStore {
            path: cli.config_path.clone(),
        };
        let settings = config.load();
        let persisted_style = settings.style;
        Self {
            settings,
            config,
            refresh_generation: 0,
            demo: None,
            demo_generation: 0,
            main_window: None,
            options_window: None,
            no_icon: cli.no_icon,
            options_tab_request: None,
            style_override: None,
            persisted_style,
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(override_style) = self.style_override {
            if self.settings.style == override_style {
                let mut settings = self.settings.clone();
                settings.style = self.persisted_style;
                return self.config.save(&settings);
            }
        }
        self.config.save(&self.settings)
    }

    /// 套用環境變數樣式覆寫（不寫回設定檔）。
    pub fn apply_style_override(&mut self, style: ClockStyle) {
        self.persisted_style = self.settings.style;
        self.style_override = Some(style);
        self.settings.style = style;
    }

    /// 使用者明確切換樣式後清除覆寫，之後存檔以新樣式為準。
    pub fn clear_style_override(&mut self) {
        self.style_override = None;
        self.persisted_style = self.settings.style;
    }

    pub fn request_refresh(&mut self) {
        self.refresh_generation = self.refresh_generation.wrapping_add(1);
    }

    pub fn request_demo(&mut self, kind: DemoKind) {
        self.demo_generation = self.demo_generation.wrapping_add(1);
        self.demo = Some(DemoRequest {
            kind,
            generation: self.demo_generation,
        });
    }
}

/// 滑鼠懸停時不透明、離開時回到設定透明度（原版 MouseEnter/MouseLeave 動畫；
/// macOS 版直接切換 alphaValue，無動畫）。下限 0.05 避免視窗完全消失無法操作
/// （原版透明度滑桿可到 100% 透明）。
pub fn effective_opacity(settings: &ClockSettings, hovered: bool) -> f64 {
    if hovered {
        1.0
    } else {
        settings.common.opacity.clamp(0.05, 1.0)
    }
}

/// 視窗層級：TopMost → floating(3)；其餘（含 Pin）→ normal(0)。
/// Pin 僅禁止拖曳（原版語意），不再降為桌面層級(-1)：前版 Pin 時
/// level=-1 低於一般視窗，點選時鐘無法浮到其他視窗之上
/// （使用者 2026-12-19 回報；其設定 pin=true、top_most=false）。
/// Pin 的所有 Space 顯示/Exposé 不移動由 collection behavior 處理，
/// 與層級無關。點擊浮起見 [`bring_to_front`]。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn window_level(settings: &ClockSettings) -> i64 {
    if settings.common.top_most { 3 } else { 0 }
}

/// NSWindowCollectionBehavior：Pin/TopMost 時 CanJoinAllSpaces(1<<0)
/// 加 Stationary(1<<4) 與 IgnoresCycle(1<<6)，跟隨一般桌面 Space、
/// Space 切換時不滑動、不進 Cmd+Tab 循環。
/// 刻意不含 FullScreenAuxiliary(1<<8)：該旗標允許視窗出現在其他
/// app 的全螢幕 Space 內，會蓋住全螢幕播放的影片（使用者
/// 2026-12-22 回報，pin=true/top_most=false）。但實測移除後仍
/// 蓋住 Brave/YouTube 全螢幕：CanJoinAllSpaces 本身即跟進全螢幕
/// Space，單靠 collection behavior 無法「跟隨一般 Space 但不進
/// 全螢幕 Space」。故保留 CanJoinAllSpaces，另以
/// [`other_app_fullscreen_covers`] 偵測其他 app 全螢幕視窗，
/// 期間主視窗 orderOut、退出後恢復（macos::update_click_through
/// 的 50ms 輪詢內節流檢查）。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn collection_behavior(settings: &ClockSettings) -> u64 {
    if settings.common.top_most || settings.common.pin {
        (1 << 0) | (1 << 4) | (1 << 6)
    } else {
        0
    }
}

/// 螢幕/視窗矩形（CG 座標，左上原點）：(x, y, width, height)。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub type RectF = (f64, f64, f64, f64);

/// CGWindowList 視窗摘要：(owner_pid, layer, alpha, bounds)。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub type WindowSummary = (i64, i64, f64, RectF);

/// 是否有其他 app 的全螢幕視窗覆蓋時鐘所在螢幕。
///
/// 判定（2026-12-22 於使用者 Mac 實測 CGWindowList 資料校準）：
/// layer=0（Dock 為 layer 20 且 bounds 為全螢幕尺寸，必須排除；
/// 桌面/背景圖片為負 layer）、alpha>0、bounds 與某螢幕 frame
/// 幾乎相等（容差 2/4pt），且包含時鐘中心（其他螢幕全螢幕
/// 不隱藏本螢幕時鐘）。一般最大化視窗只填 visibleFrame
/// （高 1350/1440、y=30），不誤判；自家視窗（設定頁等）排除。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn other_app_fullscreen_covers(
    windows: &[WindowSummary],
    own_pid: i64,
    clock_center: (f64, f64),
    screens: &[RectF],
) -> bool {
    windows.iter().any(|&(pid, layer, alpha, bounds)| {
        if pid == own_pid || layer != 0 || alpha <= 0.01 {
            return false;
        }
        let (x, y, w, h) = bounds;
        let contains_center = clock_center.0 >= x
            && clock_center.0 <= x + w
            && clock_center.1 >= y
            && clock_center.1 <= y + h;
        contains_center
            && screens.iter().any(|&(sx, sy, sw, sh)| {
                (x - sx).abs() <= 2.0
                    && (y - sy).abs() <= 2.0
                    && (w - sw).abs() <= 4.0
                    && (h - sh).abs() <= 4.0
            })
    })
}

/// 螢幕組態簽名：各螢幕 frame（四捨五入至整數 pt）清單。
/// 睡眠喚醒/螢幕重接期間組態會連續變化，簽名改變即視為
/// 組態未穩定。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub type ScreenSignature = Vec<(i64, i64, i64, i64)>;

/// 位置守衛決策狀態機（macOS）：睡眠喚醒/螢幕重接時系統會
/// 自行搬移視窗（2026-12-26 使用者回報：喚醒後時鐘由
/// top=36 被搬到 Y=390，設定檔保存位置未被覆寫），且 GPUI
/// 不處理螢幕組態變更通知。守衛在既有 50ms 輪詢中比對
/// 視窗實際 origin 與保存位置（htchome_core 的
/// guard_window_origin），組態穩定後移回。
///
/// 規則：
/// - 螢幕組態簽名改變 → 重設計時，組態穩定滿 800ms 前不動作
///   （重接期間解析度/鏡像/排列連續變化，避免追著暫時組態跑）。
/// - 滑鼠按鍵按下中（使用者拖曳）→ 不動作並重設偏離計時；
///   拖曳結束 mouse-up 即保存新位置，目標隨之更新，不會拉回。
/// - 偏離保存位置超過 1pt 且持續滿 400ms（喚醒後組態與睡前
///   相同、簽名未變的情況靠此計時）→ 移回保存位置。
///
/// 外部視窗管理工具搬移時鐘也會被守衛移回：位置以 app 保存
/// 值為準（Pin 語意延伸），文件已註明。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Default)]
pub struct PositionGuard {
    signature: Option<ScreenSignature>,
    signature_stable_since_ms: u64,
    deviating_since_ms: Option<u64>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl PositionGuard {
    pub const fn new() -> Self {
        Self {
            signature: None,
            signature_stable_since_ms: 0,
            deviating_since_ms: None,
        }
    }

    /// 每輪輪詢呼叫；回傳 Some(desired) 表示應立即把視窗
    /// origin 移回 desired（CG 座標，左上原點）。
    pub fn update(
        &mut self,
        now_ms: u64,
        signature: ScreenSignature,
        current: (f64, f64),
        desired: (f64, f64),
        buttons_pressed: bool,
    ) -> Option<(f64, f64)> {
        if self.signature.as_ref() != Some(&signature) {
            self.signature = Some(signature);
            self.signature_stable_since_ms = now_ms;
            self.deviating_since_ms = None;
            return None;
        }
        if buttons_pressed {
            self.deviating_since_ms = None;
            return None;
        }
        let deviated = (current.0 - desired.0).abs() > 1.0 || (current.1 - desired.1).abs() > 1.0;
        if !deviated {
            self.deviating_since_ms = None;
            return None;
        }
        let since = *self.deviating_since_ms.get_or_insert(now_ms);
        if now_ms.saturating_sub(self.signature_stable_since_ms) >= 800
            && now_ms.saturating_sub(since) >= 400
        {
            self.deviating_since_ms = None;
            return Some(desired);
        }
        None
    }
}

/// 點選主視窗時啟動 app 並把視窗帶到最前面（同層級視窗之首）。
/// Accessory（隱藏 Dock）app 點選視窗時系統不一定啟動 app，
/// 故主動 activate + makeKeyAndOrderFront；TopMost 時 level=3
/// 本就在一般視窗之上，此呼叫只確保 key 狀態。Windows 點選
/// 自然浮起，無需處理。
#[cfg(target_os = "macos")]
pub fn bring_to_front(window: &Window) {
    macos::bring_to_front(window);
}

#[cfg(not(target_os = "macos"))]
pub fn bring_to_front(_window: &Window) {}

/// 設定視窗 app icon（Windows 工作列按鈕/Alt-Tab/標題列；
/// macOS 由 .app bundle icon 處理）。主視窗在
/// apply_main_window_behavior 內設定，設定視窗開啟時另呼叫。
#[cfg(target_os = "windows")]
pub fn set_window_icon(window: &Window) {
    windows::set_window_icon(window);
}

#[cfg(not(target_os = "windows"))]
pub fn set_window_icon(_window: &Window) {}

/// 套用主視窗共通行為：置頂/Pin 層級、透明度、不可拖曳（Pin）、
/// 隱藏 traffic light、無陰影。開啟視窗後、設定變更後、hover 變更時呼叫。
#[cfg(target_os = "macos")]
pub fn apply_main_window_behavior(window: &Window, settings: &ClockSettings, hovered: bool) {
    macos::apply_main_window_behavior(window, settings, hovered, true);
}

#[cfg(target_os = "windows")]
pub fn apply_main_window_behavior(window: &Window, settings: &ClockSettings, hovered: bool) {
    windows::apply_main_window_behavior(window, settings, hovered, true);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn apply_main_window_behavior(_window: &Window, _settings: &ClockSettings, _hovered: bool) {}

/// 同 [`apply_main_window_behavior`]，但不設定 NSWindow alpha（強制 1.0）：
/// FlipClock 的透明度由 animation::hover_opacity_container 以 0.3s 動畫
/// 處理，兩者同時套用會使有效透明度變成平方，故 FlipClock 走此路徑，
/// 其餘樣式（無動畫容器）走一般路徑。
#[cfg(target_os = "macos")]
pub fn apply_main_window_behavior_without_alpha(
    window: &Window,
    settings: &ClockSettings,
    hovered: bool,
) {
    macos::apply_main_window_behavior(window, settings, hovered, false);
}

#[cfg(target_os = "windows")]
pub fn apply_main_window_behavior_without_alpha(
    window: &Window,
    settings: &ClockSettings,
    hovered: bool,
) {
    windows::apply_main_window_behavior(window, settings, hovered, false);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn apply_main_window_behavior_without_alpha(
    _window: &Window,
    _settings: &ClockSettings,
    _hovered: bool,
) {
}

/// 在主視窗上彈出原生右鍵選單（NSMenu，可超出視窗範圍、含 Demo 子選單與勾選狀態）。
/// 項目對齊原版：天氣樣式為 Demo(Clouds/Lightning/Snow/Rain) / Refresh /
/// Show forecast bar（勾選，無地點時停用）/ Pin / Show on top of all windows /
/// Options / Close；非天氣樣式僅 Pin / TopMost / Options / Close。
/// 點選結果經 [`crate::menu`] 命令佇列傳回 GPUI 主迴圈執行。
#[cfg(target_os = "macos")]
pub fn pop_up_context_menu(
    window: &Window,
    settings: &ClockSettings,
    position: gpui::Point<gpui::Pixels>,
) {
    macos::pop_up_context_menu(window, settings, position);
}

#[cfg(target_os = "windows")]
pub fn pop_up_context_menu(
    window: &Window,
    settings: &ClockSettings,
    position: gpui::Point<gpui::Pixels>,
) {
    windows::pop_up_context_menu(window, settings, position);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn pop_up_context_menu(
    _window: &Window,
    _settings: &ClockSettings,
    _position: gpui::Point<gpui::Pixels>,
) {
}

/// 目前樣式/預報狀態的滑鼠可互動矩形（設計座標）與
/// 視窗設計尺寸。預報列僅在實際顯示時可互動
/// （show_forecast + show_weather + 有地點，與各樣式
/// forecast_visible 判定一致；無地點時預報不顯示）。
pub fn hit_rects_for(settings: &ClockSettings) -> (Vec<crate::styles::HitRect>, (f32, f32)) {
    let forecast = settings.show_forecast
        && settings.show_weather
        && settings
            .location_code
            .as_deref()
            .is_some_and(|c| !c.is_empty());
    (
        crate::styles::style_hit_rects(settings.style, forecast),
        crate::styles::style_window_size(settings.style, forecast),
    )
}

/// 滑鼠互動範圍限底版+預報列、透明空白 click-through：
/// macOS 以輪詢游標位置動態切換 NSWindow
/// ignoresMouseEvents（游標在矩形外且無按鍵按下時
/// 穿透到桌面圖示；按鍵按下中不穿透，避免拖曳中斷），
/// 並以位置守衛把睡眠喚醒/螢幕重接後被系統搬移的視窗
/// 移回保存位置 `desired_origin`（CG 座標；None 不守衛）。
/// Windows 由 subclass WM_NCHITTEST 回 HTTRANSPARENT
/// 處理（見 windows 模組），此處 no-op。
#[cfg(target_os = "macos")]
pub fn update_click_through(
    window: &Window,
    settings: &ClockSettings,
    desired_origin: Option<(f64, f64)>,
) {
    macos::update_click_through(window, settings, desired_origin);
}

#[cfg(not(target_os = "macos"))]
pub fn update_click_through(
    _window: &Window,
    _settings: &ClockSettings,
    _desired_origin: Option<(f64, f64)>,
) {
}

/// 開始拖曳主視窗（左鍵按下且未 Pin 時呼叫）。
/// macOS 走 GPUI 實作；Windows GPUI 未實作，改 Win32 訊息（見 windows 模組）。
#[cfg(target_os = "windows")]
pub fn start_window_move(window: &Window) {
    windows::start_window_move(window);
}

#[cfg(not(target_os = "windows"))]
pub fn start_window_move(window: &Window) {
    window.start_window_move();
}

/// 更新原生選單（系統匣）用的設定快照；macOS 選單開啟時即時建立，無需快照。
#[cfg(target_os = "windows")]
pub fn update_menu_settings(settings: &ClockSettings) {
    windows::update_menu_settings(settings);
}

#[cfg(not(target_os = "windows"))]
pub fn update_menu_settings(_settings: &ClockSettings) {}

/// 結束程式前移除系統匣圖示（Windows；macOS status item 隨程序結束消失）。
#[cfg(target_os = "windows")]
pub fn remove_tray_icon() {
    windows::remove_tray_icon();
}

#[cfg(not(target_os = "windows"))]
pub fn remove_tray_icon() {}

/// 從 ICO 容器挑選最接近目標尺寸的圖示資源，回傳 (offset, len)。
/// ICO 目錄：reserved(2) type(2) count(2)，每筆 16 bytes
/// （width/height 各 1 byte，0 表示 256；bytesInRes offset 8、imageOffset 12）。
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn ico_best_entry(ico: &[u8], target: u32) -> Option<(usize, usize)> {
    if ico.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut best: Option<(u32, usize, usize)> = None;
    for i in 0..count {
        let entry = 6 + i * 16;
        if entry + 16 > ico.len() {
            break;
        }
        let width = match ico[entry] {
            0 => 256,
            w => w as u32,
        };
        let len = u32::from_le_bytes(ico[entry + 8..entry + 12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(ico[entry + 12..entry + 16].try_into().ok()?) as usize;
        if offset + len > ico.len() || len == 0 {
            continue;
        }
        let diff = width.abs_diff(target);
        if best.is_none_or(|(best_diff, _, _)| diff < best_diff) {
            best = Some((diff, offset, len));
        }
    }
    best.map(|(_, offset, len)| (offset, len))
}

/// Dock 圖示顯示/隱藏（原版 ShowTaskbarIcon 的 macOS 等效）。
/// `use_tray_icon=true`（不顯示工作列圖示）→ Accessory（無 Dock 圖示）；
/// 反之 Regular。注意：Accessory 時 menu bar 仍顯示 app 選單（GPUI 設定）。
/// Dock 隱藏僅在選單列圖示存在時才成立（use_tray_icon 且非
/// --no-icon），否則保留 Dock 圖示避免無入口可開啟設定/結束。
#[cfg(target_os = "macos")]
pub fn sync_dock_icon(settings: &ClockSettings, no_icon: bool) {
    macos::set_activation_policy(!settings.common.use_tray_icon || no_icon);
}

#[cfg(not(target_os = "macos"))]
pub fn sync_dock_icon(_settings: &ClockSettings, _no_icon: bool) {}

/// 啟動/開啟失敗的錯誤回報：Windows release 無 console
/// （windows_subsystem = "windows"），改寫入 %TEMP% log 並彈
/// MessageBox，避免靜默吞掉；其他平台同時 eprintln + temp log。
pub fn report_error(message: &str) {
    eprintln!("{message}");
    let log_path = std::env::temp_dir().join("htchome-clock-error.log");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        use std::io::Write as _;
        let _ = writeln!(file, "{message}");
    }
    #[cfg(target_os = "windows")]
    windows::message_box_error(message);
}

/// Tray/status item 選單命令（原生選單回呼經佇列傳回 GPUI 主迴圈處理）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    Close,
    LaunchWidget(PathBuf),
}

static TRAY_COMMANDS: Mutex<VecDeque<TrayCommand>> = Mutex::new(VecDeque::new());

pub fn push_tray_command(command: TrayCommand) {
    if let Ok(mut queue) = TRAY_COMMANDS.lock() {
        queue.push_back(command);
    }
}

/// 原生選單是否正在追蹤（NSMenu popUp 的巢狀 run loop 期間）。
/// 命令 poll 迴圈在此期間不執行佇列命令，避免選單未關閉時重入更新。
static MENU_TRACKING: AtomicBool = AtomicBool::new(false);

pub fn menu_is_tracking() -> bool {
    MENU_TRACKING.load(Ordering::SeqCst)
}

pub fn drain_tray_commands() -> Vec<TrayCommand> {
    match TRAY_COMMANDS.lock() {
        Ok(mut queue) => queue.drain(..).collect(),
        Err(_) => Vec::new(),
    }
}

/// 同步 menu bar status item（`enabled = use_tray_icon && !no_icon`）。
/// 選單對齊原版 tray：Widgets 子選單（找到的兄弟 widget）+ Close。
#[cfg(target_os = "macos")]
pub fn sync_status_item(enabled: bool) {
    macos::sync_status_item(enabled);
}

#[cfg(target_os = "windows")]
pub fn sync_status_item(enabled: bool) {
    windows::sync_status_item(enabled);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn sync_status_item(_enabled: bool) {}

/// 尋找兄弟 widget（原版檢查同目錄 Weather.exe 等是否存在）。
/// 搜尋：執行檔同目錄的 binary、.app 同層目錄、~/Applications、/Applications。
pub fn find_sibling_widgets() -> Vec<(String, PathBuf)> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let home_apps = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = &exe_dir {
        dirs.push(dir.clone());
        // .app bundle：Contents/MacOS → 上三層為 .app 所在目錄。
        if let Some(apps_dir) = dir.ancestors().nth(3) {
            dirs.push(apps_dir.to_path_buf());
        }
    }
    if let Some(dir) = home_apps {
        dirs.push(dir);
    }
    dirs.push(PathBuf::from("/Applications"));

    #[cfg(not(target_os = "windows"))]
    let widgets = [
        ("Weather", "htchome-weather", "HTC Home Weather.app"),
        ("Photos", "htchome-photos", "HTC Home Photos.app"),
        ("News", "htchome-news", "HTC Home News.app"),
    ];
    #[cfg(target_os = "windows")]
    let widgets = [
        ("Weather", "htchome-weather.exe", "htchome-weather.exe"),
        ("Photos", "htchome-photos.exe", "htchome-photos.exe"),
        ("News", "htchome-news.exe", "htchome-news.exe"),
    ];
    let mut found = Vec::new();
    for (label, binary, app) in widgets {
        'search: for dir in &dirs {
            for name in [app, binary] {
                let candidate = dir.join(name);
                if candidate.exists() {
                    found.push((label.to_string(), candidate));
                    break 'search;
                }
            }
        }
    }
    found
}

/// Windows 子程序一律 CREATE_NO_WINDOW，避免 GUI app 跳出
/// 終端機視窗（cmd/reg/tar 等）；其他平台 no-op。
pub fn no_window(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// 播放天氣音效 wav：Windows 走 WinMM PlaySound（無子程序），
/// 其他平台由呼叫端 afplay。
#[cfg(target_os = "windows")]
pub fn play_wav_file(path: &Path) {
    windows::play_wav_file(path);
}

pub fn launch_widget(path: &Path) -> std::io::Result<()> {
    if path.extension().is_some_and(|e| e == "app") {
        std::process::Command::new("/usr/bin/open")
            .arg(path)
            .spawn()?;
    } else {
        no_window(&mut std::process::Command::new(path)).spawn()?;
    }
    Ok(())
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = no_window(&mut std::process::Command::new("cmd"))
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    }
}

/// LaunchAgent label（與打包腳本 bundle id 相同）。
#[cfg(not(target_os = "windows"))]
pub const LAUNCH_AGENT_LABEL: &str = "tw.yrc.htchome.clock";

#[cfg(not(target_os = "windows"))]
pub fn launch_agent_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/LaunchAgents")
        .join(format!("{LAUNCH_AGENT_LABEL}.plist"))
}

#[cfg(not(target_os = "windows"))]
fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// LaunchAgent plist 內容（純函式，供測試）。自訂 config 時帶 `-c <path>`，
/// 與原版登錄機碼只寫 exe 路徑相比多保留 config 參數。
#[cfg(not(target_os = "windows"))]
pub fn launch_agent_plist(exe: &Path, config_path: Option<&Path>) -> String {
    let mut args = format!(
        "        <string>{}</string>\n",
        xml_escape(&exe.display().to_string())
    );
    if let Some(config) = config_path {
        args.push_str("        <string>-c</string>\n");
        args.push_str(&format!(
            "        <string>{}</string>\n",
            xml_escape(&config.display().to_string())
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
{args}    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    )
}

/// 同步開機啟動：Windows 寫入/刪除登錄 Run 值（原版行為）；
/// macOS 寫入或移除 LaunchAgent plist（不立即 bootstrap，下次登入生效；
/// 停用時嘗試 bootout 已載入的 agent，失敗忽略）。
#[cfg(target_os = "windows")]
pub fn sync_autostart(enabled: bool, config_path: Option<&Path>) -> std::io::Result<()> {
    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if enabled {
        let exe = std::env::current_exe()?;
        let mut value = format!("\"{}\"", exe.display());
        if let Some(config) = config_path {
            value.push_str(&format!(" -c \"{}\"", config.display()));
        }
        let status = no_window(&mut std::process::Command::new("reg"))
            .args([
                "add",
                RUN_KEY,
                "/v",
                "HTC Home Clock",
                "/t",
                "REG_SZ",
                "/d",
                &value,
                "/f",
            ])
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other("reg add 失敗"));
        }
    } else {
        let _ = no_window(&mut std::process::Command::new("reg"))
            .args(["delete", RUN_KEY, "/v", "HTC Home Clock", "/f"])
            .status();
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn sync_autostart(enabled: bool, config_path: Option<&Path>) -> std::io::Result<()> {
    let path = launch_agent_path();
    if enabled {
        let exe = std::env::current_exe()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, launch_agent_plist(&exe, config_path))?;
    } else {
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        let uid = std::process::Command::new("/usr/bin/id")
            .arg("-u")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if !uid.is_empty() {
            let _ = std::process::Command::new("/bin/launchctl")
                .args(["bootout", &format!("gui/{uid}/{LAUNCH_AGENT_LABEL}")])
                .output();
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::CString;
    use std::ptr;
    use std::sync::Mutex;

    use gpui::Window;
    use htchome_core::settings::ClockSettings;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{AnyThread, MainThreadMarker, class, define_class, msg_send, sel};
    use objc2_foundation::NSObject;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::{
        DemoKind, PositionGuard, RectF, ScreenSignature, TrayCommand, WindowSummary,
        effective_opacity, find_sibling_widgets, other_app_fullscreen_covers, push_tray_command,
        style_has_weather, window_level,
    };
    use crate::menu::{ContextMenuCommand, push_context_command};

    fn ns_window(window: &Window) -> Option<*mut AnyObject> {
        let handle = <Window as HasWindowHandle>::window_handle(window).ok()?;
        match handle.as_raw() {
            RawWindowHandle::AppKit(appkit) => {
                let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
                // SAFETY: 指標來自 GPUI 的 AppKit window handle，為有效 NSView；
                // 呼叫端皆在 GPUI 主執行緒（事件/觀察回呼）。
                let ns_window: *mut AnyObject = unsafe { msg_send![view, window] };
                if ns_window.is_null() {
                    None
                } else {
                    Some(ns_window)
                }
            }
            _ => None,
        }
    }

    /// HyperGlass（macOS 26+ NSGlassEffectView）橋接：把形狀化
    /// 玻璃子 view 插在 GPUI view 之下（同 superview、below），
    /// GPUI 透明底版讓真折射透出。類別不存在（macOS <26）
    /// 時 hyper_glass_available=false，樣式 fallback 自繪。
    pub fn hyper_glass_available() -> bool {
        objc2::runtime::AnyClass::get(c"NSGlassEffectView").is_some()
    }

    thread_local! {
        static HYPER_GLASS_VIEWS: std::cell::RefCell<Vec<usize>> =
            const { std::cell::RefCell::new(Vec::new()) };
        static HYPER_GLASS_LAST: std::cell::RefCell<Option<super::HyperGlassSyncKey>> =
            const { std::cell::RefCell::new(None) };
    }

    pub fn sync_hyper_glass(window: &Window, rects: &[(f32, f32, f32, f32, f32)]) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        // 先取得 view / frame 再比對快取：鍵含 frame 與 view
        // 身分（見 super::hyper_glass_sync_key），視窗 resize
        // 完成或主視窗重開後必重新同步，不殘留舊高度換算的
        // 玻璃位置。取不到 handle 時不寫快取，下一幀重試。
        let handle = <Window as HasWindowHandle>::window_handle(window);
        let Ok(handle) = handle else { return };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return;
        };
        let gpui_view = appkit.ns_view.as_ptr().cast::<AnyObject>();
        // SAFETY: gpui_view 為 GPUI 有效 NSView，主執行緒呼叫；
        // 所有 selector 皆 AppKit 公開 API，參數型別對齊簽章
        // （NSRect 以 objc2_foundation 型別傳遞）。
        unsafe {
            let superview: *mut AnyObject = msg_send![gpui_view, superview];
            let flipped: bool = if superview.is_null() {
                false
            } else {
                msg_send![superview, isFlipped]
            };
            let gpui_frame: objc2_foundation::NSRect = msg_send![gpui_view, frame];
            let key = super::hyper_glass_sync_key(
                gpui_view as usize,
                flipped,
                (
                    gpui_frame.origin.x,
                    gpui_frame.origin.y,
                    gpui_frame.size.width,
                    gpui_frame.size.height,
                ),
                rects,
            );
            let unchanged = HYPER_GLASS_LAST.with(|last| last.borrow().as_ref() == Some(&key));
            if unchanged {
                return;
            }
            // 移除舊 glass views。
            HYPER_GLASS_VIEWS.with(|views| {
                for ptr in views.borrow_mut().drain(..) {
                    let view = ptr as *mut AnyObject;
                    let _: () = msg_send![view, removeFromSuperview];
                    let _: () = msg_send![view, release];
                }
            });
            if rects.is_empty() || !hyper_glass_available() {
                HYPER_GLASS_LAST.with(|last| *last.borrow_mut() = Some(key));
                return;
            }
            if superview.is_null() {
                return;
            }
            let cls =
                objc2::runtime::AnyClass::get(c"NSGlassEffectView").expect("checked available");
            for &(x, y, w, h, radius) in rects {
                let view: *mut AnyObject = msg_send![cls, alloc];
                let view: *mut AnyObject = msg_send![view, init];
                if view.is_null() {
                    continue;
                }
                // 座標換算：GPUI 左上原點 -> superview 座標。
                let origin_x = gpui_frame.origin.x + x as f64;
                let origin_y = if flipped {
                    gpui_frame.origin.y + y as f64
                } else {
                    gpui_frame.origin.y + gpui_frame.size.height - y as f64 - h as f64
                };
                let frame = objc2_foundation::NSRect::new(
                    objc2_foundation::NSPoint::new(origin_x, origin_y),
                    objc2_foundation::NSSize::new(w as f64, h as f64),
                );
                let _: () = msg_send![view, setFrame: frame];
                // autoresizing：superview 高度變化（視窗 resize
                // 先於下一幀 render 同步）時保持與上緣距離，
                // 玻璃不先停留在舊高度位置。非 flipped 座標
                // 上緣為 MaxYMargin(32)；flipped 為 MinYMargin(8)。
                let mask: usize = if flipped { 8 } else { 32 };
                let _: () = msg_send![view, setAutoresizingMask: mask];
                let _: () = msg_send![view, setCornerRadius: radius as f64];
                // NSGlassEffectViewStyleRegular = 0（預設即 regular，
                // 明確設定避免未來預設變更；selector 不存在時跳過）。
                if msg_send![view, respondsToSelector: sel!(setStyle:)] {
                    let _: () = msg_send![view, setStyle: 0isize];
                }
                // 插在 GPUI view 之下：不吃事件（GPUI view 覆蓋
                // 全視窗在其上），折射透出透明底版。
                // NSWindowBelow = -1。
                let _: () = msg_send![
                    superview,
                    addSubview: view,
                    positioned: -1isize,
                    relativeTo: gpui_view
                ];
                HYPER_GLASS_VIEWS.with(|views| views.borrow_mut().push(view as usize));
            }
            HYPER_GLASS_LAST.with(|last| *last.borrow_mut() = Some(key));
            if std::env::var_os("HTCHOME_HYPER_DEBUG").is_some() {
                eprintln!(
                    "[hyper] flipped={flipped} gpui_frame={:?} rects={rects:?}",
                    gpui_frame
                );
                // 傾印 superview 子 view 層級（類別+frame），
                // 驗證 glass view 在 GPUI view 之下且位置正確
                // （SSH 無螢幕截圖權限時的結構證據）。
                let subviews: *mut AnyObject = msg_send![superview, subviews];
                let count: usize = msg_send![subviews, count];
                for i in 0..count {
                    let sub: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                    let cls_name: *mut AnyObject = msg_send![sub, className];
                    let utf8: *const std::ffi::c_char = msg_send![cls_name, UTF8String];
                    let name = if utf8.is_null() {
                        "?".to_string()
                    } else {
                        std::ffi::CStr::from_ptr(utf8)
                            .to_string_lossy()
                            .into_owned()
                    };
                    let frame: objc2_foundation::NSRect = msg_send![sub, frame];
                    eprintln!("[hyper] subview[{i}] {name} frame={frame:?}");
                }
            }
        }
    }

    pub fn apply_main_window_behavior(
        window: &Window,
        settings: &ClockSettings,
        hovered: bool,
        apply_alpha: bool,
    ) {
        let Some(ns_window) = ns_window(window) else {
            return;
        };
        // 不含 FullScreenAuxiliary，避免蓋住全螢幕影片，見
        // super::collection_behavior 說明。
        let behavior: u64 = super::collection_behavior(settings);
        // SAFETY: ns_window 為有效 NSWindow，主執行緒呼叫；參數型別與
        // AppKit 方法簽章相符（NSInteger/NSUInteger/CGFloat/BOOL）。
        unsafe {
            let _: () = msg_send![ns_window, setLevel: window_level(settings)];
            let _: () = msg_send![ns_window, setCollectionBehavior: behavior];
            let alpha = if apply_alpha {
                effective_opacity(settings, hovered)
            } else {
                1.0
            };
            let _: () = msg_send![ns_window, setAlphaValue: alpha];
            let _: () = msg_send![ns_window, setMovable: !settings.common.pin];
            let _: () = msg_send![ns_window, setMovableByWindowBackground: false];
            let _: () = msg_send![ns_window, setHasShadow: false];
            // 無邊框：隱藏 traffic light（0=close, 1=miniaturize, 2=zoom）。
            for button_kind in 0..3i64 {
                let button: *mut AnyObject =
                    msg_send![ns_window, standardWindowButton: button_kind];
                if !button.is_null() {
                    let _: () = msg_send![button, setHidden: true];
                }
            }
        }
    }

    pub fn bring_to_front(window: &Window) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let Some(ns_window) = ns_window(window) else {
            return;
        };
        // SAFETY: 主執行緒 AppKit 呼叫；sharedApplication 與
        // ns_window 皆有效。activateIgnoringOtherApps 在
        // Accessory policy 下也能啟動 app（macOS 14+ 的
        // activate() 對 accessory app 效果較弱，故用此 API）。
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
            let _: () = msg_send![ns_window, makeKeyAndOrderFront: ptr::null_mut::<AnyObject>()];
        }
    }

    // 全螢幕偵測狀態（主執行緒 thread_local）：隱藏中旗標、
    // 上次檢查時間（50ms 輪詢內節流至 200ms）、連續未偵測次數
    // （恢復前需連續 2 次，避免退出全螢幕動畫中途 bounds 已非
    // 全螢幕時時鐘提早浮現在縮小中的影片上）。
    thread_local! {
        static FULLSCREEN_HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static FULLSCREEN_LAST_CHECK: std::cell::Cell<Option<std::time::Instant>> =
            const { std::cell::Cell::new(None) };
        static FULLSCREEN_CLEAR_STREAK: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    }

    /// 所有螢幕 frame（AppKit 座標，左下原點；第一台為主螢幕）。
    /// SAFETY: 呼叫端須在主執行緒。
    unsafe fn screen_frames() -> Vec<objc2_foundation::NSRect> {
        unsafe {
            let screens_array: *mut AnyObject = msg_send![class!(NSScreen), screens];
            let count: usize = msg_send![screens_array, count];
            let mut frames: Vec<objc2_foundation::NSRect> = Vec::new();
            for i in 0..count {
                let screen: *mut AnyObject = msg_send![screens_array, objectAtIndex: i];
                let screen_frame: objc2_foundation::NSRect = msg_send![screen, frame];
                frames.push(screen_frame);
            }
            frames
        }
    }

    // 位置守衛狀態（主執行緒 thread_local）與單調時鐘起點。
    thread_local! {
        static POSITION_GUARD: std::cell::RefCell<PositionGuard> =
            const { std::cell::RefCell::new(PositionGuard::new()) };
        static POSITION_GUARD_EPOCH: std::cell::Cell<Option<std::time::Instant>> =
            const { std::cell::Cell::new(None) };
    }

    /// 睡眠喚醒/螢幕重接後把被系統搬移的主視窗移回保存位置
    /// （決策規則見 super::PositionGuard）。desired 為 CG 座標
    /// （左上原點）；全螢幕隱藏期間亦執行，恢復顯示時已在原位。
    fn update_position_guard(ns_window: *mut AnyObject, desired: Option<(f64, f64)>) {
        let Some(desired) = desired else {
            return;
        };
        let now_ms = POSITION_GUARD_EPOCH.with(|epoch| {
            let start = epoch.get().unwrap_or_else(|| {
                let now = std::time::Instant::now();
                epoch.set(Some(now));
                now
            });
            start.elapsed().as_millis() as u64
        });
        // SAFETY: 主執行緒 AppKit 呼叫；ns_window 有效。
        let (signature, current, frame, main_height, buttons_pressed) = unsafe {
            let frame: objc2_foundation::NSRect = msg_send![ns_window, frame];
            let frames = screen_frames();
            let main_height = frames.first().map_or(0.0, |f| f.size.height);
            let signature: ScreenSignature = frames
                .iter()
                .map(|f| {
                    (
                        f.origin.x.round() as i64,
                        f.origin.y.round() as i64,
                        f.size.width.round() as i64,
                        f.size.height.round() as i64,
                    )
                })
                .collect();
            // AppKit 左下原點 → CG 左上原點。
            let current = (
                frame.origin.x,
                main_height - (frame.origin.y + frame.size.height),
            );
            let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
            (signature, current, frame, main_height, buttons != 0)
        };
        if main_height <= 0.0 {
            return;
        }
        let action = POSITION_GUARD.with(|guard| {
            guard
                .borrow_mut()
                .update(now_ms, signature, current, desired, buttons_pressed)
        });
        if let Some((x, y)) = action {
            // CG 左上原點 → AppKit 左下原點 origin。
            let origin = objc2_foundation::NSPoint::new(x, main_height - y - frame.size.height);
            // SAFETY: 主執行緒；setFrameOrigin: 為 NSWindow 公開 API。
            unsafe {
                let _: () = msg_send![ns_window, setFrameOrigin: origin];
            }
        }
    }

    /// 其他 app 全螢幕覆蓋時鐘螢幕期間 orderOut 主視窗，退出後
    /// orderFrontRegardless 恢復（位置不變；計時/天氣更新不受
    /// 影響，GPUI 迴圈照常）。回傳 true 表示目前隱藏中，
    /// 呼叫端應略過 click-through 處理。
    fn update_fullscreen_visibility(ns_window: *mut AnyObject) -> bool {
        let now = std::time::Instant::now();
        let due = FULLSCREEN_LAST_CHECK.with(|last| match last.get() {
            Some(at) if now.duration_since(at) < std::time::Duration::from_millis(200) => false,
            _ => {
                last.set(Some(now));
                true
            }
        });
        if !due {
            return FULLSCREEN_HIDDEN.with(|hidden| hidden.get());
        }
        // SAFETY: 主執行緒 AppKit 呼叫；ns_window 有效。
        let (clock_center, screens) = unsafe {
            let frame: objc2_foundation::NSRect = msg_send![ns_window, frame];
            let frames = screen_frames();
            // AppKit 座標左下原點（主螢幕 origin 0,0），CG 座標
            // 左上原點：cg_y = 主螢幕高 - (y + height)。
            let main_height = frames.first().map_or(0.0, |f| f.size.height);
            let screens: Vec<RectF> = frames
                .iter()
                .map(|f| {
                    (
                        f.origin.x,
                        main_height - (f.origin.y + f.size.height),
                        f.size.width,
                        f.size.height,
                    )
                })
                .collect();
            let center = (
                frame.origin.x + frame.size.width / 2.0,
                main_height - (frame.origin.y + frame.size.height / 2.0),
            );
            (center, screens)
        };
        let windows = onscreen_window_summaries();
        let covers = other_app_fullscreen_covers(
            &windows,
            i64::from(std::process::id()),
            clock_center,
            &screens,
        );
        if covers {
            FULLSCREEN_CLEAR_STREAK.with(|streak| streak.set(0));
            if !FULLSCREEN_HIDDEN.with(|hidden| hidden.replace(true)) {
                // SAFETY: 主執行緒；orderOut: 為 NSWindow 公開 API。
                unsafe {
                    let _: () = msg_send![ns_window, orderOut: ptr::null_mut::<AnyObject>()];
                }
            }
            true
        } else if FULLSCREEN_HIDDEN.with(|hidden| hidden.get()) {
            let streak = FULLSCREEN_CLEAR_STREAK.with(|streak| {
                let next = streak.get().saturating_add(1);
                streak.set(next);
                next
            });
            if streak >= 2 {
                FULLSCREEN_HIDDEN.with(|hidden| hidden.set(false));
                FULLSCREEN_CLEAR_STREAK.with(|streak| streak.set(0));
                // SAFETY: 主執行緒；orderFrontRegardless 為
                // NSWindow 公開 API，Accessory app 未啟動時也能
                // 把視窗帶回畫面（不搶 key focus）。
                unsafe {
                    let _: () = msg_send![ns_window, orderFrontRegardless];
                }
                false
            } else {
                true
            }
        } else {
            false
        }
    }

    /// CGWindowListCopyWindowInfo 摘要（onscreen、排除桌面元素）。
    /// 只讀 pid/layer/alpha/bounds，不需螢幕錄製權限（視窗標題
    /// 才需要，本函式不讀）。
    fn onscreen_window_summaries() -> Vec<WindowSummary> {
        use std::ffi::c_void;
        #[link(name = "CoreGraphics", kind = "framework")]
        unsafe extern "C" {
            fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *const c_void;
        }
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFArrayGetCount(array: *const c_void) -> isize;
            fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
            fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
            fn CFStringCreateWithCString(
                alloc: *const c_void,
                c_str: *const std::ffi::c_char,
                encoding: u32,
            ) -> *const c_void;
            fn CFNumberGetValue(
                number: *const c_void,
                number_type: isize,
                value: *mut c_void,
            ) -> bool;
            fn CFRelease(cf: *const c_void);
        }
        const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
        const K_CF_NUMBER_SINT64: isize = 4;
        const K_CF_NUMBER_DOUBLE: isize = 13;
        // kCGWindowListOptionOnScreenOnly | ExcludeDesktopElements
        const OPTIONS: u32 = (1 << 0) | (1 << 4);
        // SAFETY: CoreGraphics/CoreFoundation 公開 C API；回傳的
        // CFArray 依 Create Rule 釋放，字典值為 borrowed 不釋放，
        // 自建 CFString key 用後釋放。型別檢查：值為 null 時
        // 回傳預設值（pid/layer -1、alpha/bounds 0），判定函式
        // 會排除。
        unsafe {
            let make_key = |name: &str| {
                let c_name = CString::new(name).unwrap_or_default();
                CFStringCreateWithCString(ptr::null(), c_name.as_ptr(), K_CF_STRING_ENCODING_UTF8)
            };
            let key_pid = make_key("kCGWindowOwnerPID");
            let key_layer = make_key("kCGWindowLayer");
            let key_alpha = make_key("kCGWindowAlpha");
            let key_bounds = make_key("kCGWindowBounds");
            let key_x = make_key("X");
            let key_y = make_key("Y");
            let key_width = make_key("Width");
            let key_height = make_key("Height");
            let get_i64 = |dict: *const c_void, key: *const c_void| -> i64 {
                let value = CFDictionaryGetValue(dict, key);
                let mut out: i64 = -1;
                if !value.is_null() {
                    CFNumberGetValue(value, K_CF_NUMBER_SINT64, (&raw mut out).cast::<c_void>());
                }
                out
            };
            let get_f64 = |dict: *const c_void, key: *const c_void| -> f64 {
                let value = CFDictionaryGetValue(dict, key);
                let mut out: f64 = 0.0;
                if !value.is_null() {
                    CFNumberGetValue(value, K_CF_NUMBER_DOUBLE, (&raw mut out).cast::<c_void>());
                }
                out
            };
            let list = CGWindowListCopyWindowInfo(OPTIONS, 0);
            let mut summaries = Vec::new();
            if !list.is_null() {
                for index in 0..CFArrayGetCount(list) {
                    let dict = CFArrayGetValueAtIndex(list, index);
                    if dict.is_null() {
                        continue;
                    }
                    let bounds_dict = CFDictionaryGetValue(dict, key_bounds);
                    let bounds: RectF = if bounds_dict.is_null() {
                        (0.0, 0.0, 0.0, 0.0)
                    } else {
                        (
                            get_f64(bounds_dict, key_x),
                            get_f64(bounds_dict, key_y),
                            get_f64(bounds_dict, key_width),
                            get_f64(bounds_dict, key_height),
                        )
                    };
                    summaries.push((
                        get_i64(dict, key_pid),
                        get_i64(dict, key_layer),
                        get_f64(dict, key_alpha),
                        bounds,
                    ));
                }
                CFRelease(list);
            }
            for key in [
                key_pid, key_layer, key_alpha, key_bounds, key_x, key_y, key_width, key_height,
            ] {
                if !key.is_null() {
                    CFRelease(key);
                }
            }
            summaries
        }
    }

    pub fn update_click_through(
        window: &Window,
        settings: &ClockSettings,
        desired_origin: Option<(f64, f64)>,
    ) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        let Some(ns_window) = ns_window(window) else {
            return;
        };
        // 睡眠喚醒/螢幕重接後移回保存位置（見 PositionGuard）。
        update_position_guard(ns_window, desired_origin);
        // 其他 app 全螢幕期間隱藏主視窗（CanJoinAllSpaces 會跟進
        // 全螢幕 Space，見 super::collection_behavior 說明）。
        if update_fullscreen_visibility(ns_window) {
            return;
        }
        let (rects, (design_w, _design_h)) = super::hit_rects_for(settings);
        // SAFETY: 主執行緒 AppKit 呼叫；NSEvent 類別方法
        // mouseLocation（螢幕座標、左下原點）與
        // pressedMouseButtons 為公開 API。
        unsafe {
            let buttons: usize = msg_send![class!(NSEvent), pressedMouseButtons];
            let frame: objc2_foundation::NSRect = msg_send![ns_window, frame];
            let mouse: objc2_foundation::NSPoint = msg_send![class!(NSEvent), mouseLocation];
            // 換算為設計座標（左上原點）：視窗實際寬 /
            // 設計寬 = Widget Size scale（points）。
            let scale = if design_w > 0.0 {
                (frame.size.width / design_w as f64) as f32
            } else {
                1.0
            };
            let local_x = ((mouse.x - frame.origin.x) as f32) / scale;
            let local_y = ((frame.size.height - (mouse.y - frame.origin.y)) as f32) / scale;
            let inside = crate::styles::point_in_hit_rects(&rects, local_x, local_y);
            // 按鍵按下中（拖曳/點擊進行中）永不穿透。
            let ignore = !inside && buttons == 0;
            let current: bool = msg_send![ns_window, ignoresMouseEvents];
            if current != ignore {
                let _: () = msg_send![ns_window, setIgnoresMouseEvents: ignore];
            }
        }
    }

    pub fn set_activation_policy(regular: bool) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        // NSApplicationActivationPolicy: Regular=0, Accessory=1。
        let policy: i64 = if regular { 0 } else { 1 };
        // SAFETY: 主執行緒；sharedApplication 為有效 NSApplication。
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let _: bool = msg_send![app, setActivationPolicy: policy];
        }
    }

    fn ns_string(text: &str) -> *mut AnyObject {
        let c_string = CString::new(text).unwrap_or_default();
        // SAFETY: c_string 在呼叫期間有效；回傳 autoreleased NSString。
        unsafe { msg_send![class!(NSString), stringWithUTF8String: c_string.as_ptr()] }
    }

    define_class!(
        // SAFETY: NSObject 無 subclassing 特殊要求；不實作 Drop，ivars 由巨集管理。
        #[unsafe(super(NSObject))]
        struct TrayTarget;

        impl TrayTarget {
            #[unsafe(method(trayClose:))]
            fn tray_close(&self, _sender: *mut AnyObject) {
                push_tray_command(TrayCommand::Close);
            }

            #[unsafe(method(trayOptions:))]
            fn tray_options(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::OpenOptions);
            }

            #[unsafe(method(trayAbout:))]
            fn tray_about(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::OpenAbout);
            }

            #[unsafe(method(ctxDemo:))]
            fn ctx_demo(&self, sender: *mut AnyObject) {
                // SAFETY: sender 為我們建立的 NSMenuItem，tag 為 DemoKind 索引。
                let tag: i64 = unsafe { msg_send![sender, tag] };
                if let Some(kind) = DemoKind::ALL.get(tag as usize) {
                    push_context_command(ContextMenuCommand::Demo(*kind));
                }
            }

            #[unsafe(method(ctxRefresh:))]
            fn ctx_refresh(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::Refresh);
            }

            #[unsafe(method(ctxForecast:))]
            fn ctx_forecast(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::ToggleForecast);
            }

            #[unsafe(method(ctxPin:))]
            fn ctx_pin(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::TogglePin);
            }

            #[unsafe(method(ctxTopMost:))]
            fn ctx_top_most(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::ToggleTopMost);
            }

            #[unsafe(method(ctxOptions:))]
            fn ctx_options(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::OpenOptions);
            }

            #[unsafe(method(ctxClose:))]
            fn ctx_close(&self, _sender: *mut AnyObject) {
                push_context_command(ContextMenuCommand::Close);
            }

            #[unsafe(method(popPendingMenu:))]
            fn pop_pending_menu(&self, _sender: *mut AnyObject) {
                // 由 performSelector:afterDelay: 在 run loop 觸發，此時已離開
                // GPUI 事件處理（entity/App 借用已釋放），選單追蹤的巢狀
                // run loop 期間 timer callback 更新 entity 不會重入借用。
                let pending = PENDING_MENU
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                if let Some((view, settings, x, y)) = pending {
                    pop_up_context_menu_now(view as *mut AnyObject, &settings, x, y);
                }
            }

            #[unsafe(method(trayWidget:))]
            fn tray_widget(&self, sender: *mut AnyObject) {
                // SAFETY: sender 為我們建立的 NSMenuItem，tag 為 widget 索引。
                let tag: i64 = unsafe { msg_send![sender, tag] };
                if let Ok(widgets) = WIDGET_PATHS.lock() {
                    if let Some(path) = widgets.get(tag as usize) {
                        push_tray_command(TrayCommand::LaunchWidget(path.clone()));
                    }
                }
            }
        }
    );

    static WIDGET_PATHS: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
    /// 待彈出的右鍵選單（NSView 指標、設定快照、GPUI 座標）。
    static PENDING_MENU: Mutex<Option<(usize, ClockSettings, f32, f32)>> = Mutex::new(None);
    /// 以原始指標保存 status item / target（Retained::into_raw 洩漏一份參照，
    /// 程序生命週期內有效；僅主執行緒存取）。
    static STATUS_ITEM: Mutex<Option<usize>> = Mutex::new(None);
    static TRAY_TARGET: Mutex<Option<usize>> = Mutex::new(None);

    fn menu_item(
        title: &str,
        action: Option<objc2::runtime::Sel>,
        target: *mut AnyObject,
        tag: i64,
        enabled: bool,
    ) -> *mut AnyObject {
        menu_item_checked(title, action, target, tag, enabled, false)
    }

    fn menu_item_checked(
        title: &str,
        action: Option<objc2::runtime::Sel>,
        target: *mut AnyObject,
        tag: i64,
        enabled: bool,
        checked: bool,
    ) -> *mut AnyObject {
        // SAFETY: 主執行緒建立 NSMenuItem；action 為 TrayTarget 方法或 nil。
        unsafe {
            let item: *mut AnyObject = msg_send![class!(NSMenuItem), alloc];
            let item: *mut AnyObject = msg_send![
                item,
                initWithTitle: ns_string(title),
                action: action,
                keyEquivalent: ns_string("")
            ];
            if !target.is_null() {
                let _: () = msg_send![item, setTarget: target];
            }
            let _: () = msg_send![item, setTag: tag];
            let _: () = msg_send![item, setEnabled: enabled];
            // NSControlStateValueOn = 1, Off = 0。
            let _: () = msg_send![item, setState: if checked { 1i64 } else { 0i64 }];
            item
        }
    }

    /// 選單 target 單例（洩漏保存，程序生命週期內有效；僅主執行緒呼叫）。
    fn tray_target() -> *mut AnyObject {
        let mut target_slot = TRAY_TARGET.lock().unwrap_or_else(|e| e.into_inner());
        match *target_slot {
            Some(ptr) => ptr as *mut AnyObject,
            None => {
                let target = TrayTarget::alloc().set_ivars(());
                // SAFETY: TrayTarget 為 NSObject subclass，主執行緒 init。
                let target: Retained<TrayTarget> = unsafe { msg_send![super(target), init] };
                let ptr = Retained::into_raw(target).cast::<AnyObject>();
                *target_slot = Some(ptr as usize);
                ptr
            }
        }
    }

    pub fn pop_up_context_menu(
        window: &Window,
        settings: &ClockSettings,
        position: gpui::Point<gpui::Pixels>,
    ) {
        if MainThreadMarker::new().is_none() || super::menu_is_tracking() {
            return;
        }
        let handle = match <Window as HasWindowHandle>::window_handle(window) {
            Ok(handle) => handle,
            Err(_) => return,
        };
        let view = match handle.as_raw() {
            RawWindowHandle::AppKit(appkit) => appkit.ns_view.as_ptr().cast::<AnyObject>(),
            _ => return,
        };
        // 不可在此同步 popUp：呼叫端在 GPUI 事件處理中（entity 借用中），
        // NSMenu 追蹤的巢狀 run loop 會 drain main dispatch queue，
        // 每秒 timer 的 entity update 重入借用而 panic/abort
        // （2026-12-17 crash）。改以 performSelector:afterDelay:0 延後到
        // run loop 下一輪、離開 GPUI 事件處理後再彈出。
        {
            let mut pending = PENDING_MENU.lock().unwrap_or_else(|e| e.into_inner());
            if pending.is_some() {
                return;
            }
            *pending = Some((
                view as usize,
                settings.clone(),
                position.x.as_f32(),
                position.y.as_f32(),
            ));
        }
        let target = tray_target();
        // SAFETY: 主執行緒；target 為 TrayTarget 單例，selector 存在。
        unsafe {
            let _: () = msg_send![
                target,
                performSelector: sel!(popPendingMenu:),
                withObject: ptr::null_mut::<AnyObject>(),
                afterDelay: 0.0f64
            ];
        }
    }

    fn pop_up_context_menu_now(
        view: *mut AnyObject,
        settings: &ClockSettings,
        position_x: f32,
        position_y: f32,
    ) {
        let target = tray_target();
        // SAFETY: 主執行緒 AppKit 呼叫；view 為 GPUI NSView，座標為 points。
        unsafe {
            let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
            let menu: *mut AnyObject = msg_send![menu, initWithTitle: ns_string("")];
            let _: () = msg_send![menu, setAutoenablesItems: false];
            let add = |item: *mut AnyObject| {
                let _: () = msg_send![menu, addItem: item];
            };
            let separator = || {
                let item: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
                add(item);
            };

            let lang = &settings.common.language;
            let tr = htchome_ui::settings_ui::tr;
            if style_has_weather(settings.style) {
                // Demo 子選單。
                let demo_item = menu_item(tr(lang, "Demo", "示範"), None, ptr::null_mut(), 0, true);
                let submenu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
                let submenu: *mut AnyObject =
                    msg_send![submenu, initWithTitle: ns_string(tr(lang, "Demo", "示範"))];
                let _: () = msg_send![submenu, setAutoenablesItems: false];
                for (index, kind) in DemoKind::ALL.iter().enumerate() {
                    let entry = menu_item(
                        match kind {
                            DemoKind::Clouds => tr(lang, "Clouds", "雲"),
                            DemoKind::Lightning => tr(lang, "Lightning", "閃電"),
                            DemoKind::Snow => tr(lang, "Snow", "雪"),
                            DemoKind::Rain => tr(lang, "Rain", "雨"),
                        },
                        Some(sel!(ctxDemo:)),
                        target,
                        index as i64,
                        true,
                    );
                    let _: () = msg_send![submenu, addItem: entry];
                }
                let _: () = msg_send![demo_item, setSubmenu: submenu];
                add(demo_item);

                add(menu_item(
                    tr(lang, "Refresh", "重新整理"),
                    Some(sel!(ctxRefresh:)),
                    target,
                    0,
                    true,
                ));
                // 原版 ContextMenuOpened：無地點時 ShowForecast 停用。
                let has_location = settings
                    .location_code
                    .as_deref()
                    .is_some_and(|code| !code.is_empty());
                add(menu_item_checked(
                    tr(lang, "Show forecast bar", "顯示預報列"),
                    Some(sel!(ctxForecast:)),
                    target,
                    0,
                    has_location,
                    settings.show_forecast,
                ));
                separator();
            }

            add(menu_item_checked(
                tr(lang, "Pin", "釘選"),
                Some(sel!(ctxPin:)),
                target,
                0,
                true,
                settings.common.pin,
            ));
            add(menu_item_checked(
                tr(lang, "Show on top of all windows", "顯示在所有視窗最上層"),
                Some(sel!(ctxTopMost:)),
                target,
                0,
                true,
                settings.common.top_most,
            ));
            separator();
            add(menu_item(
                tr(lang, "Options…", "設定⋯"),
                Some(sel!(ctxOptions:)),
                target,
                0,
                true,
            ));
            add(menu_item(
                tr(lang, "Close", "關閉"),
                Some(sel!(ctxClose:)),
                target,
                0,
                true,
            ));

            // GPUI 座標原點左上、NSView 左下，y 需翻轉。
            let bounds: objc2_foundation::NSRect = msg_send![view, bounds];
            let location = objc2_foundation::NSPoint::new(
                position_x as f64,
                bounds.size.height - position_y as f64,
            );
            super::MENU_TRACKING.store(true, super::Ordering::SeqCst);
            let _: bool = msg_send![
                menu,
                popUpMenuPositioningItem: ptr::null_mut::<AnyObject>(),
                atLocation: location,
                inView: view
            ];
            super::MENU_TRACKING.store(false, super::Ordering::SeqCst);
        }
    }

    pub fn sync_status_item(enabled: bool) {
        if MainThreadMarker::new().is_none() {
            return;
        }
        // SAFETY: 以下皆主執行緒 AppKit 呼叫；指標來自 AppKit 或 into_raw 保存。
        unsafe {
            let status_bar: *mut AnyObject = msg_send![class!(NSStatusBar), systemStatusBar];
            let mut slot = STATUS_ITEM.lock().unwrap_or_else(|e| e.into_inner());
            if !enabled {
                if let Some(ptr) = slot.take() {
                    let item = ptr as *mut AnyObject;
                    let _: () = msg_send![status_bar, removeStatusItem: item];
                    // 釋放 into_raw 保存的參照。
                    drop(Retained::<AnyObject>::from_raw(item));
                }
                return;
            }

            let item = match *slot {
                Some(ptr) => ptr as *mut AnyObject,
                None => {
                    // NSVariableStatusItemLength = -1。
                    let item: *mut AnyObject = msg_send![status_bar, statusItemWithLength: -1.0f64];
                    let retained = Retained::<AnyObject>::retain(item)
                        .expect("statusItemWithLength 回傳有效物件");
                    *slot = Some(Retained::into_raw(retained) as usize);
                    item
                }
            };

            // 按鈕圖示：SF Symbol clock（template，隨 menu bar 外觀反色），
            // 失敗時退回文字標題。
            let button: *mut AnyObject = msg_send![item, button];
            if !button.is_null() {
                let image: *mut AnyObject = msg_send![
                    class!(NSImage),
                    imageWithSystemSymbolName: ns_string("clock"),
                    accessibilityDescription: ns_string("HTC Home")
                ];
                if !image.is_null() {
                    let _: () = msg_send![image, setTemplate: true];
                    let _: () = msg_send![button, setImage: image];
                    // NSImageOnly = 1。
                    let _: () = msg_send![button, setImagePosition: 1i64];
                    let _: () = msg_send![button, setTitle: ns_string("")];
                } else {
                    let _: () = msg_send![button, setTitle: ns_string("HTC")];
                }
                let _: () = msg_send![button, setToolTip: ns_string("HTC Home")];
            }

            let target = tray_target();

            // 選單：設定/關於（Dock 隱藏時選單列為主要入口）+
            // Widgets 子選單 + 關閉。
            let widgets = find_sibling_widgets();
            if let Ok(mut paths) = WIDGET_PATHS.lock() {
                *paths = widgets.iter().map(|(_, p)| p.clone()).collect();
            }
            let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
            let menu: *mut AnyObject = msg_send![menu, initWithTitle: ns_string("")];
            let _: () = msg_send![menu, setAutoenablesItems: false];

            let zh = htchome_ui::settings_ui::system_prefers_zh_tw();
            let options = menu_item(
                if zh { "設定⋯" } else { "Options…" },
                Some(sel!(trayOptions:)),
                target,
                0,
                true,
            );
            let _: () = msg_send![menu, addItem: options];
            let about = menu_item(
                if zh { "關於⋯" } else { "About…" },
                Some(sel!(trayAbout:)),
                target,
                0,
                true,
            );
            let _: () = msg_send![menu, addItem: about];

            let widgets_item = menu_item(
                if htchome_ui::settings_ui::system_prefers_zh_tw() {
                    "Widget"
                } else {
                    "Widgets"
                },
                None,
                ptr::null_mut(),
                0,
                true,
            );
            let submenu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
            let submenu: *mut AnyObject = msg_send![submenu, initWithTitle: ns_string("Widget")];
            let _: () = msg_send![submenu, setAutoenablesItems: false];
            if widgets.is_empty() {
                let none = menu_item("(未安裝其他 widget)", None, ptr::null_mut(), 0, false);
                let _: () = msg_send![submenu, addItem: none];
            } else {
                for (index, (label, _)) in widgets.iter().enumerate() {
                    let entry =
                        menu_item(label, Some(sel!(trayWidget:)), target, index as i64, true);
                    let _: () = msg_send![submenu, addItem: entry];
                }
            }
            let _: () = msg_send![widgets_item, setSubmenu: submenu];
            let _: () = msg_send![menu, addItem: widgets_item];

            let separator: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
            let _: () = msg_send![menu, addItem: separator];
            let close = menu_item(
                if zh { "關閉" } else { "Close" },
                Some(sel!(trayClose:)),
                target,
                0,
                true,
            );
            let _: () = msg_send![menu, addItem: close];

            let _: () = msg_send![item, setMenu: menu];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parse_original_dash_c() {
        let cli = CliOptions::parse(["-c", "/tmp/Clock.config"]);
        assert_eq!(cli.config_path, Some(PathBuf::from("/tmp/Clock.config")));
        let cli = CliOptions::parse(["/c", "custom.json", "-noicon"]);
        assert_eq!(cli.config_path, Some(PathBuf::from("custom.json")));
        assert!(cli.no_icon);
        let cli = CliOptions::parse(["--config=/tmp/x.json", "--open-options", "--demo=rain"]);
        assert_eq!(cli.config_path, Some(PathBuf::from("/tmp/x.json")));
        assert!(cli.open_options);
        assert_eq!(cli.demo, Some(DemoKind::Rain));
        // 無 -c 時 .config 參數不視為設定檔（原版需 -c 才啟用）。
        let cli = CliOptions::parse(["/tmp/Clock.config"]);
        assert_eq!(cli.config_path, None);
    }

    #[test]
    fn style_sizes_match_original() {
        assert_eq!(
            style_base_size(ClockStyle::FlipClock, false),
            (500.0, 200.0)
        );
        assert_eq!(style_base_size(ClockStyle::FlipClock, true), (500.0, 292.0));
        assert_eq!(
            style_base_size(ClockStyle::AnalogClockBig, false),
            (300.0, 300.0)
        );
        assert_eq!(
            style_base_size(ClockStyle::AnalogClockSmall, false),
            (220.0, 220.0)
        );
        assert_eq!(
            style_base_size(ClockStyle::DualClock, false),
            (422.0, 200.0)
        );
        assert_eq!(
            options_kind(ClockStyle::AnalogClockSmall),
            OptionsKind::Analog
        );
        assert_eq!(options_kind(ClockStyle::DualClock), OptionsKind::Dual);
        assert_eq!(options_kind(ClockStyle::Sense4FlipClock), OptionsKind::Flip);
    }

    #[test]
    fn level_and_opacity_rules() {
        let mut settings = ClockSettings::default();
        assert_eq!(window_level(&settings), 0);
        settings.common.pin = true;
        // Pin 僅拖曳鎖定，層級維持 normal，點選才能浮到最上層。
        assert_eq!(window_level(&settings), 0);
        settings.common.top_most = true;
        assert_eq!(window_level(&settings), 3);
        settings.common.opacity = 0.0;
        assert_eq!(effective_opacity(&settings, false), 0.05);
        assert_eq!(effective_opacity(&settings, true), 1.0);
    }

    #[test]
    fn collection_behavior_never_enters_fullscreen_space() {
        // FullScreenAuxiliary(1<<8) 會讓時鐘蓋住其他 app 的
        // 全螢幕影片，任何 Pin/TopMost 組合都不得含此旗標；
        // Pin/TopMost 仍跟隨一般桌面 Space。
        const FULL_SCREEN_AUXILIARY: u64 = 1 << 8;
        const ALL_SPACES_STATIONARY_IGNORES_CYCLE: u64 = (1 << 0) | (1 << 4) | (1 << 6);
        let mut settings = ClockSettings::default();
        assert_eq!(collection_behavior(&settings), 0);
        settings.common.pin = true;
        assert_eq!(
            collection_behavior(&settings),
            ALL_SPACES_STATIONARY_IGNORES_CYCLE
        );
        assert_eq!(collection_behavior(&settings) & FULL_SCREEN_AUXILIARY, 0);
        settings.common.pin = false;
        settings.common.top_most = true;
        assert_eq!(
            collection_behavior(&settings),
            ALL_SPACES_STATIONARY_IGNORES_CYCLE
        );
        assert_eq!(collection_behavior(&settings) & FULL_SCREEN_AUXILIARY, 0);
    }

    #[test]
    fn fullscreen_detection_covers_only_other_app_fullscreen() {
        // 2026-12-22 使用者 Mac 實測值：螢幕 3440x1440、
        // visibleFrame 高 1350（CG y=30）、Dock layer 20 全螢幕
        // bounds、時鐘中心約 (1690, 162)。
        let screens = [(0.0, 0.0, 3440.0, 1440.0)];
        let center = (1690.0, 162.0);
        let own_pid = 24946;
        // Brave/YouTube 全螢幕：layer 0、bounds = 螢幕 frame。
        assert!(other_app_fullscreen_covers(
            &[(2124, 0, 1.0, (0.0, 0.0, 3440.0, 1440.0))],
            own_pid,
            center,
            &screens,
        ));
        // 一般最大化（visibleFrame）不誤判。
        assert!(!other_app_fullscreen_covers(
            &[(2124, 0, 1.0, (0.0, 30.0, 3440.0, 1350.0))],
            own_pid,
            center,
            &screens,
        ));
        // Dock layer 20 全螢幕 bounds 不誤判。
        assert!(!other_app_fullscreen_covers(
            &[(1255, 20, 1.0, (0.0, 0.0, 3440.0, 1440.0))],
            own_pid,
            center,
            &screens,
        ));
        // 自家視窗不觸發。
        assert!(!other_app_fullscreen_covers(
            &[(own_pid, 0, 1.0, (0.0, 0.0, 3440.0, 1440.0))],
            own_pid,
            center,
            &screens,
        ));
        // 其他螢幕全螢幕（不含時鐘中心）不隱藏。
        let two_screens = [(0.0, 0.0, 3440.0, 1440.0), (3440.0, 0.0, 1920.0, 1080.0)];
        assert!(!other_app_fullscreen_covers(
            &[(2124, 0, 1.0, (3440.0, 0.0, 1920.0, 1080.0))],
            own_pid,
            center,
            &two_screens,
        ));
        // 透明視窗不觸發。
        assert!(!other_app_fullscreen_covers(
            &[(2124, 0, 0.0, (0.0, 0.0, 3440.0, 1440.0))],
            own_pid,
            center,
            &screens,
        ));
    }

    #[test]
    fn position_guard_restores_after_wake_same_configuration() {
        // 使用者實測：保存 (1390,36)，喚醒後視窗被搬到
        // (1390,390)，螢幕組態與睡前相同（簽名未變）。
        let signature = vec![(0, 0, 3440, 1440)];
        let desired = (1390.0, 36.0);
        let moved = (1390.0, 390.0);
        let mut guard = PositionGuard::new();
        // 啟動後組態穩定、位置正確：不動作。
        assert_eq!(
            guard.update(0, signature.clone(), desired, desired, false),
            None
        );
        assert_eq!(
            guard.update(10_000, signature.clone(), desired, desired, false),
            None
        );
        // 喚醒後偏離：持續滿 400ms 才移回（避開喚醒動畫）。
        assert_eq!(
            guard.update(20_000, signature.clone(), moved, desired, false),
            None
        );
        assert_eq!(
            guard.update(20_399, signature.clone(), moved, desired, false),
            None
        );
        assert_eq!(
            guard.update(20_400, signature.clone(), moved, desired, false),
            Some(desired)
        );
        // 移回後位置正確：不再動作。
        assert_eq!(
            guard.update(20_450, signature.clone(), desired, desired, false),
            None
        );
    }

    #[test]
    fn position_guard_waits_for_configuration_to_settle() {
        // 螢幕重接：組態連續變化（暫時解析度→最終組態），
        // 穩定滿 800ms 前不追著暫時組態搬移。
        let desired = (1390.0, 36.0);
        let moved = (700.0, 390.0);
        let mut guard = PositionGuard::new();
        assert_eq!(
            guard.update(0, vec![(0, 0, 3440, 1440)], desired, desired, false),
            None
        );
        // 重接中暫時組態（簽名改變）：不動作。
        assert_eq!(
            guard.update(10_000, vec![(0, 0, 1920, 1080)], moved, desired, false),
            None
        );
        assert_eq!(
            guard.update(10_500, vec![(0, 0, 1920, 1080)], moved, desired, false),
            None
        );
        // 回到最終組態（簽名再變）：重新計時。
        assert_eq!(
            guard.update(11_000, vec![(0, 0, 3440, 1440)], moved, desired, false),
            None
        );
        assert_eq!(
            guard.update(11_050, vec![(0, 0, 3440, 1440)], moved, desired, false),
            None
        );
        assert_eq!(
            guard.update(11_799, vec![(0, 0, 3440, 1440)], moved, desired, false),
            None
        );
        assert_eq!(
            guard.update(11_800, vec![(0, 0, 3440, 1440)], moved, desired, false),
            Some(desired)
        );
    }

    #[test]
    fn position_guard_never_fights_user_drag() {
        // 使用者拖曳中（按鍵按下）偏離再久也不拉回；放開後
        // mouse-up 已保存新位置，目標更新為新位置即無偏離。
        let signature = vec![(0, 0, 3440, 1440)];
        let mut guard = PositionGuard::new();
        assert_eq!(
            guard.update(0, signature.clone(), (1390.0, 36.0), (1390.0, 36.0), false),
            None
        );
        for now in [10_000, 11_000, 12_000] {
            assert_eq!(
                guard.update(now, signature.clone(), (500.0, 500.0), (1390.0, 36.0), true),
                None
            );
        }
        // 放開且新位置已保存：不動作。
        assert_eq!(
            guard.update(
                12_050,
                signature.clone(),
                (500.0, 500.0),
                (500.0, 500.0),
                false
            ),
            None
        );
        // 1pt 內誤差視為未偏離。
        assert_eq!(
            guard.update(
                20_000,
                signature.clone(),
                (500.5, 499.5),
                (500.0, 500.0),
                false
            ),
            None
        );
        assert_eq!(
            guard.update(21_000, signature, (500.5, 499.5), (500.0, 500.0), false),
            None
        );
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn launch_agent_plist_contains_exe_and_config() {
        let plist = launch_agent_plist(
            Path::new("/Applications/HTC Home Clock.app/Contents/MacOS/htchome-clock"),
            Some(Path::new("/tmp/a&b.json")),
        );
        assert!(plist.contains("tw.yrc.htchome.clock"));
        assert!(plist.contains("htchome-clock</string>"));
        assert!(plist.contains("<string>-c</string>"));
        assert!(plist.contains("/tmp/a&amp;b.json"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
    }

    #[test]
    fn window_size_is_content_times_scale_all_styles() {
        // 13 skin × 預報展開/收合 × 代表 scale（含 100% 與
        // 20/90/130/200%）：視窗尺寸恆 = 內容尺寸 × scale，
        // 切換 scale 當下 resize 目標即此值，不殘留舊尺寸。
        for style in ALL_STYLES {
            for forecast in [false, true] {
                let (base_w, base_h) = style_base_size(style, forecast);
                for scale in [0.2, 0.9, 1.0, 1.3, 2.0] {
                    let mut settings = ClockSettings {
                        style,
                        show_forecast: forecast,
                        show_weather: true,
                        show_wind_speed: false,
                        show_humidity: false,
                        ..ClockSettings::default()
                    };
                    settings.common.scale = scale;
                    let size = style_window_size(&settings);
                    assert!(
                        (size.width.as_f32() - base_w * scale as f32).abs() < 0.01,
                        "{style:?} forecast={forecast} scale={scale} width {} != {}",
                        size.width.as_f32(),
                        base_w * scale as f32
                    );
                    assert!(
                        (size.height.as_f32() - base_h * scale as f32).abs() < 0.01,
                        "{style:?} forecast={forecast} scale={scale} height {} != {}",
                        size.height.as_f32(),
                        base_h * scale as f32
                    );
                }
            }
        }
    }

    #[test]
    fn hyper_glass_sync_key_tracks_window_frame() {
        // 回歸：scale 90%->100% 時矩形已是新 scale、視窗高
        // 仍是舊值（非同步 resize 未完成）的同步結果，不得
        // 與 resize 完成後同矩形的同步視為相同而 cache-hit，
        // 否則玻璃停留在舊高度換算位置（預報列跑版）。
        let rects = [
            (54.0, 44.0, 726.0, 171.0, 17.0),
            (54.0, 227.0, 726.0, 74.0, 17.0),
        ];
        let before_resize = hyper_glass_sync_key(1, false, (0.0, 0.0, 749.0, 307.0), &rects);
        let after_resize = hyper_glass_sync_key(1, false, (0.0, 0.0, 832.0, 341.0), &rects);
        assert_ne!(before_resize, after_resize);
        assert_eq!(
            after_resize,
            hyper_glass_sync_key(1, false, (0.0, 0.0, 832.0, 341.0), &rects)
        );
        // 主視窗重開（新 view）同矩形同尺寸亦須重新同步。
        assert_ne!(
            after_resize,
            hyper_glass_sync_key(2, false, (0.0, 0.0, 832.0, 341.0), &rects)
        );
    }

    #[test]
    fn ico_best_entry_picks_closest_size() {
        // 合成 ICO：16x16 與 32x32 兩筆。
        let mut ico = vec![0u8; 6 + 32 + 8];
        ico[2] = 1; // type = icon
        ico[4] = 2; // count
        ico[6] = 16;
        ico[6 + 8] = 4; // len
        ico[6 + 12] = 38; // offset
        ico[22] = 32;
        ico[22 + 8] = 4;
        ico[22 + 12] = 42;
        assert_eq!(ico_best_entry(&ico, 16), Some((38, 4)));
        assert_eq!(ico_best_entry(&ico, 32), Some((42, 4)));
        assert_eq!(ico_best_entry(&ico, 48), Some((42, 4)));
        assert_eq!(ico_best_entry(&[], 32), None);
        // 原版 clock_icon.ico 可解析且範圍有效。
        let real = include_bytes!("../../../assets/icons/clock_icon.ico");
        let (offset, len) = ico_best_entry(real, 32).expect("clock_icon.ico 應可解析");
        assert!(offset + len <= real.len());
    }

    #[test]
    fn config_store_custom_path_round_trip() {
        let dir = std::env::temp_dir().join(format!("htchome-options-test-{}", std::process::id()));
        let path = dir.join("custom.config");
        let store = ConfigStore {
            path: Some(path.clone()),
        };
        let mut settings = ClockSettings::default();
        settings.common.pin = true;
        store.save(&settings).unwrap();
        let loaded = store.load();
        assert!(loaded.common.pin);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
