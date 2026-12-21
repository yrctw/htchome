//! FlipClock 動畫與細節（對應原版 FlipTab / FlipClock / WeatherAnimation）。
//!
//! 原版參數對照：
//!
//! FlipTab 翻頁依使用者提供的 HTC Sense 3.0 參考影片逐幀復刻
//! （30fps：解鎖時小時翻一頁、分鐘連翻兩頁，每頁約 5-7 幀完成）：
//! 單頁落下 0.24s（分鐘 Speed 0.85 約 0.20s）+ 落地彈跳安定 0.09s，
//! 角度以重力 ease-in（t^1.9，起步慢、越翻越快）驅動，落地後
//! 小幅回彈（約 4 度、衰減正弦）再安定；初始 Delay 小時 0.12s、
//! 分鐘 0.08s，節奏緊湊、頁間幾乎無停頓。原版 WPF 為 0.7s
//! AccelerationRatio 0.8，影片節奏明顯較快，以影片為準。
//! GPUI 0.3.0 的 paint_image/TransformationMatrix 只有仿射變換、
//! 無真透視，因此葉片切成 24 條水平 strip，每條依 rotateX 角度
//! 做透視投影（自由邊朝觀者放大、呈梯形），相鄰 strip 投影重疊
//! 約 1.5px（來源列連續延伸）避免像素縫露出靜態舊數字（破圖），
//! 輔以角度相關明暗
//! （上半翻起漸暗、下半展開由暗漸亮）、鉸鏈陰影線、落下前
//! 下半投影與自由邊高光。葉片圖為數字圖裁切而非
//! flip_clock_tab_up/down.png（該兩張圖未在既有 assets 內）。
//!
//! 天氣動畫只在啟動（首次天氣更新）與天氣更新/Demo 觸發時播放一次，
//! 播完 overlay 消失、不常駐 repeat（原版各粒子 Storyboard 完成後移除；
//! 此處以 fx_started_at + 各狀態總時長控制，見 AnimState::effective_state）。
//! Cloud（9 朵、相位錯開、5–12s、淡入 0.3s/淡出 1s、sprite 邊緣羽化）、
//! Raindrop（Top 50→300、0.9–1.4s、opacity 0.7；小雨 25/大雨 50/雷雨 40 滴
//! 另加 7 顆 layer_drop 與 2 朵 RainCloud）、Lightning（128x128、
//! keyframe opacity 0.56s、延遲 3–5.5s+seed、白色背景閃爍）、
//! Snowflake（Top 50→300、3.5–4.5s、70% 後淡出）。
//! 原版 FlipClock.SetWeatherState 對 Snow/Fog/Wind 無 case（Snow Demo
//! 只清除畫布，是原版未完成處）；本模組依任務補上雪/霧/風，
//! 音效對照採 Weather widget 的 SetWeatherState（fog/windy/snow）。
//!
//! 預報展開/收合 0.3s（Acceleration/DecelerationRatio 0.3）、
//! 滑鼠進入/離開透明度 0.3s（進入→1、離開→Settings.Opacity）。
//!
//! Demo 整合介面：右鍵選單 / menu bar 觸發寫入 `SharedState.demo`
//! （platform::DemoRequest，含 generation），FlipClockView 觀察到
//! generation 變化時呼叫 `AnimState::start_demo(DemoWeather)`；
//! 天氣更新（set_weather_state）會清除 Demo 覆寫。
//! Demo 只播動畫不播音效（與原版 Demo 選單行為相同），且不受
//! ShowWeatherAnimation 開關限制（原版 Demo 直接呼叫 Start*Anim）。
//!
//! 驗證用環境變數：`HTCHOME_DEMO=clouds|lightning|snow|rain`、
//! `HTCHOME_FLIP_DEMO=1`（每秒翻頁）、`HTCHOME_FORCE_DETAILS=1`
//! （強制顯示體感/風速/濕度）、`HTCHOME_FORCE_REFRESHING=1`（強制進度條）。

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
#[cfg(not(target_os = "windows"))]
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::time::Instant;

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike, Weekday};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AssetSource as _, BoxShadow, Context, Div,
    IntoElement, ObjectFit, ParentElement as _, Render, RenderImage, SharedString, Styled as _,
    Window, div, img, linear_color_stop, linear_gradient, prelude::*, px, rgb, rgba,
};
use htchome_core::settings::ClockSettings;
use htchome_core::weather::{TemperatureScale, WeatherState, WindSpeedScale};
use htchome_ui::Assets;

/// 動畫 FPS 診斷（`HTCHOME_FPS_LOG=1` 輸出到 stderr，
/// `HTCHOME_FPS_LOG=<path>` append 到檔案；未設定/0 時完全停用、
/// 零成本）。記錄動畫期間每次 render 的幀間隔與元素樹建立耗時，
/// 每 5 秒或動畫結束時輸出一行彙總：平均 FPS、p50/p95/p99/最大
/// 幀間隔、>25ms 掉幀比例、build 平均/p95。render 間隔即 GPUI
/// 幀節奏（display link 對齊後等於呈現節奏）。
pub struct FrameStats {
    /// None=停用；Some("")=stderr；Some(path)=append 檔案。
    output: Option<String>,
    intervals_ms: Vec<f32>,
    builds_ms: Vec<f32>,
    last: Option<Instant>,
    window_start: Option<Instant>,
    label: String,
    kind: String,
}

impl FrameStats {
    pub fn from_env() -> Self {
        let output = match std::env::var("HTCHOME_FPS_LOG") {
            Ok(v) if v == "1" || v.eq_ignore_ascii_case("true") => Some(String::new()),
            Ok(v) if !v.is_empty() && v != "0" => Some(v),
            _ => None,
        };
        Self {
            output,
            intervals_ms: Vec::new(),
            builds_ms: Vec::new(),
            last: None,
            window_start: None,
            label: String::new(),
            kind: String::new(),
        }
    }

    /// render 開始時呼叫；回傳 token 供 [`Self::end_frame`] 計 build 耗時。
    pub fn begin_frame(&mut self, animating: bool, kind: &str, label: String) -> Option<Instant> {
        self.output.as_ref()?;
        if !animating {
            self.flush("end");
            self.last = None;
            self.window_start = None;
            return None;
        }
        let now = Instant::now();
        if let Some(last) = self.last {
            let gap_ms = now.duration_since(last).as_secs_f32() * 1000.0;
            if gap_ms > 1000.0 {
                // 與上一輪動畫間隔過久：先結算上一輪，不把空檔算進幀間隔。
                self.flush("gap");
                self.window_start = Some(now);
            } else {
                self.intervals_ms.push(gap_ms);
            }
        } else {
            self.window_start = Some(now);
        }
        self.last = Some(now);
        self.kind = kind.to_string();
        self.label = label;
        if let Some(start) = self.window_start
            && now.duration_since(start) >= Duration::from_secs(5)
        {
            self.flush("5s");
            self.window_start = Some(now);
        }
        Some(now)
    }

    pub fn end_frame(&mut self, token: Option<Instant>) {
        if let Some(start) = token {
            self.builds_ms.push(start.elapsed().as_secs_f32() * 1000.0);
        }
    }

    fn flush(&mut self, reason: &str) {
        if self.intervals_ms.len() < 10 {
            self.intervals_ms.clear();
            self.builds_ms.clear();
            return;
        }
        let mut sorted = self.intervals_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let span_ms: f32 = self.intervals_ms.iter().sum();
        let avg_fps = self.intervals_ms.len() as f32 / (span_ms / 1000.0);
        let dropped = self.intervals_ms.iter().filter(|&&ms| ms > 25.0).count();
        let mut builds = self.builds_ms.clone();
        builds.sort_by(|a, b| a.total_cmp(b));
        let build_avg = if builds.is_empty() {
            0.0
        } else {
            builds.iter().sum::<f32>() / builds.len() as f32
        };
        let line = format!(
            "[fps] {} kind={} reason={} frames={} span_s={:.2} avg_fps={:.1} \
             p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} max_ms={:.2} \
             dropped_gt25ms={} ({:.1}%) build_avg_ms={:.2} build_p95_ms={:.2}",
            self.label,
            self.kind,
            reason,
            self.intervals_ms.len() + 1,
            span_ms / 1000.0,
            avg_fps,
            percentile(&sorted, 0.50),
            percentile(&sorted, 0.95),
            percentile(&sorted, 0.99),
            sorted.last().copied().unwrap_or(0.0),
            dropped,
            dropped as f32 / self.intervals_ms.len() as f32 * 100.0,
            build_avg,
            percentile(&builds, 0.95),
        );
        match &self.output {
            Some(path) if !path.is_empty() => {
                use std::io::Write as _;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                {
                    let _ = writeln!(file, "{line}");
                }
            }
            Some(_) => eprintln!("{line}"),
            None => {}
        }
        self.intervals_ms.clear();
        self.builds_ms.clear();
    }
}

fn percentile(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f32 * q).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// 右鍵選單 Demo 項目（原版 Demo 子選單：Clouds / Lightning / Snow / Rain）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoWeather {
    Clouds,
    Lightning,
    Snow,
    Rain,
}

impl DemoWeather {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "clouds" | "cloud" => Some(Self::Clouds),
            "lightning" | "storm" | "thunder" => Some(Self::Lightning),
            "snow" => Some(Self::Snow),
            "rain" => Some(Self::Rain),
            _ => None,
        }
    }

    fn state(self) -> WeatherState {
        match self {
            Self::Clouds => WeatherState::Clouds,
            Self::Lightning => WeatherState::Storm,
            Self::Snow => WeatherState::Snow,
            // 原版 RainItemClick 呼叫 StartRainAnim(30)，介於小雨 25 與大雨 50 之間。
            Self::Rain => WeatherState::SmallRain,
        }
    }
}

/// 單頁落下時長（秒，Speed=1）：影片 30fps 逐幀每頁約 5-7 幀
/// （0.17-0.23s）完成主要翻動，採用 0.24s。
pub const FLIP_FALL_SECS: f32 = 0.24;
/// 落地彈跳安定時長（秒，Speed=1）：小幅回彈後收斂。
pub const FLIP_SETTLE_SECS: f32 = 0.09;
/// 落地回彈幅度（弧度，約 4 度）。
pub const FLIP_BOUNCE_RAD: f32 = 0.07;
/// 透視焦距（設計座標）：葉片半高約 40，自由邊朝觀者時
/// 放大約 340/(340-40)=1.13 倍，與影片梯形幅度相符。
pub const FLIP_FOCAL: f32 = 340.0;

/// 翻頁角度（弧度，0=上半靜止、pi=落到下半）：Delay 後以重力
/// ease-in 落下（角度正比 t^1.9，角速度單調加速），落地後
/// 衰減正弦回彈（角度短暫小於 pi、葉尖抬起）再安定於 pi。
/// `elapsed` 為 Delay 結束後的秒數（已除以 Speed 正規化）。
pub fn flip_angle(elapsed: f32) -> f32 {
    let pi = std::f32::consts::PI;
    if elapsed <= 0.0 {
        0.0
    } else if elapsed < FLIP_FALL_SECS {
        pi * (elapsed / FLIP_FALL_SECS).powf(1.9)
    } else {
        let v = elapsed - FLIP_FALL_SECS;
        if v >= FLIP_SETTLE_SECS {
            pi
        } else {
            pi - FLIP_BOUNCE_RAD * (-v / 0.035).exp() * (2.0 * pi * v / FLIP_SETTLE_SECS).sin()
        }
    }
}

/// 葉片上距鉸鏈 `s` 處的透視放大率（朝觀者 z=s*sin(theta)）。
pub fn flip_perspective_scale(s: f32, theta: f32) -> f32 {
    FLIP_FOCAL / (FLIP_FOCAL - s * theta.sin())
}

/// 葉片上距鉸鏈 `s` 處投影後的 y（相對鉸鏈，向上為負）。
pub fn flip_project_y(s: f32, theta: f32) -> f32 {
    -s * theta.cos() * flip_perspective_scale(s, theta)
}

/// 翻頁葉片水平 strip 數。24 條使透視梯形與明暗階梯足夠平滑；
/// 前版 14 條且 strip 投影恰接，裝置像素取整後相鄰 strip 間
/// 出現 1px 縫，露出靜態底層舊數字（錄影中分鐘下半的水平
/// 條紋碎片即舊值筆畫），故每條 strip 向自由邊延伸來源列、
/// 投影重疊約 1.5px 覆蓋縫隙。
pub const FLIP_STRIPS: usize = 24;

/// 單條 strip 的投影幾何（設計座標，y 相對鉸鏈）。
#[derive(Debug, Clone, Copy)]
pub struct FlipStripGeom {
    /// 來源列起點（距鉸鏈距離）。
    pub s0: f32,
    /// 來源列名義終點（下一條的 s0，來源連續無縫）。
    pub base_s1: f32,
    /// 含重疊延伸的來源列終點（>= base_s1，最後一條等於 leaf_h）。
    pub s1: f32,
    /// 投影後 strip 上緣（相對鉸鏈）。
    pub y_top: f32,
    /// 投影後 strip 高度（含重疊延伸）。
    pub height: f32,
    /// 非重疊區高度（明暗遮罩只覆蓋此區，避免重疊區雙重變暗）。
    pub base_height: f32,
    /// 明暗遮罩在 strip 內的 top 偏移。
    pub shade_top: f32,
    /// 來源列到投影高度的垂直縮放（height / (s1 - s0)）。
    pub sy: f32,
    /// 透視寬度放大率（strip 中點）。
    pub wscale: f32,
}

/// 計算葉片全部 strip 的投影幾何。`overlap` 為相鄰 strip 投影
/// 重疊量（設計座標，呼叫端以 1.5px / scale 換算）；延伸來源列
/// 使重疊區內容與下一條 strip 相同列一致，不拉伸、不錯位。
pub fn flip_strip_geometry(leaf_h: f32, theta: f32, overlap: f32) -> Vec<FlipStripGeom> {
    let ds = leaf_h / FLIP_STRIPS as f32;
    (0..FLIP_STRIPS)
        .map(|i| {
            let s0 = ds * i as f32;
            let base_s1 = ds * (i + 1) as f32;
            let y0 = flip_project_y(s0, theta);
            let y1 = flip_project_y(base_s1, theta);
            let base_height = (y1 - y0).abs();
            let base_sy = base_height / ds;
            // 向自由邊延伸來源列，投影多覆蓋 overlap；最後一條
            // 為自由邊本身不延伸，延伸不超過葉片範圍。
            let extra_s = if i + 1 < FLIP_STRIPS && base_sy > 1e-4 {
                (overlap / base_sy).min(leaf_h - base_s1)
            } else {
                0.0
            };
            let s1 = base_s1 + extra_s;
            let y1_ext = flip_project_y(s1, theta);
            let y_top = y0.min(y1_ext);
            let height = (y1_ext - y0).abs();
            FlipStripGeom {
                s0,
                base_s1,
                s1,
                y_top,
                height,
                base_height,
                shade_top: y0.min(y1) - y_top,
                sy: if s1 > s0 { height / (s1 - s0) } else { 0.0 },
                wscale: flip_perspective_scale((s0 + base_s1) / 2.0, theta),
            }
        })
        .collect()
}

/// 單次翻頁（Delay 後落下+彈跳安定，總時長乘 Speed）。
#[derive(Debug, Clone)]
struct Flip {
    from: u32,
    to: u32,
    started_at: Instant,
    delay: Duration,
    speed: f64,
}

impl Flip {
    fn total_duration(&self) -> Duration {
        self.delay
            + Duration::from_secs_f64(f64::from(FLIP_FALL_SECS + FLIP_SETTLE_SECS) * self.speed)
    }

    fn finish_at(&self) -> Instant {
        self.started_at + self.total_duration()
    }

    /// 目前翻頁角度（Delay 段為 0，葉片平貼上半顯示舊值）。
    fn angle_at(&self, now: Instant) -> f32 {
        let elapsed =
            now.saturating_duration_since(self.started_at).as_secs_f32() - self.delay.as_secs_f32();
        flip_angle(elapsed / self.speed as f32)
    }
}

/// 單一 FlipTab 的翻頁狀態機（原版 FlipTab.Value / Flip(d) / Delay / Speed）。
///
/// 不使用 GPUI `with_animation`：其動畫狀態以元素樹路徑為 key，祖先
/// 元素 id 變化（例如 hover 透明度容器 generation 遞增）會讓動畫重啟，
/// 造成舊值反覆整面顯示。改以 `Instant` 驅動佇列，render 時依目前
/// 時間計算相位，配合 display link frame 請求，靜止時穩定顯示目前值。
#[derive(Debug, Clone)]
pub struct FlipTabState {
    /// 已完成翻頁、靜止顯示的值。
    settled: u32,
    active: Option<Flip>,
    /// 待翻目標值與其 Delay（初始分鐘第二頁、整點等依序排入）。
    queue: VecDeque<(u32, Duration)>,
    speed: f64,
}

impl FlipTabState {
    /// 初始狀態：先顯示 `settled`，再依序翻到 `targets`（第一頁帶
    /// `first_delay`，其餘 Delay 0；原版 FirstFlipCompleted 後 Delay 歸零）。
    fn new_initial(
        settled: u32,
        targets: &[u32],
        first_delay: Duration,
        speed: f64,
        now: Instant,
    ) -> Self {
        let mut tab = Self {
            settled,
            active: None,
            queue: targets
                .iter()
                .enumerate()
                .map(|(i, &value)| (value, if i == 0 { first_delay } else { Duration::ZERO }))
                .collect(),
            speed,
        };
        tab.start_next(now);
        tab
    }

    fn start_next(&mut self, now: Instant) {
        if self.active.is_none() {
            if let Some((to, delay)) = self.queue.pop_front() {
                self.active = Some(Flip {
                    from: self.settled,
                    to,
                    started_at: now,
                    delay,
                    speed: self.speed,
                });
            }
        }
    }

    /// 推進狀態機：完成到期的翻頁並接續下一頁（下一頁起始時間為
    /// 上一頁完成時刻，避免 ticker 粒度造成間隔漂移）。
    pub fn advance(&mut self, now: Instant) {
        while let Some(flip) = &self.active {
            let finish = flip.finish_at();
            if now < finish {
                break;
            }
            self.settled = flip.to;
            self.active = None;
            self.start_next(finish);
        }
    }

    /// 值變更時排入一頁（原版 ClockTimerTick 比對 Value 後呼叫 Flip）。
    /// 與最終目標相同時不重翻（Demo/Refresh/天氣更新不應觸發翻頁）。
    pub fn observe_at(&mut self, value: u32, now: Instant) {
        self.advance(now);
        if value != self.target_value() {
            self.queue.push_back((value, Duration::ZERO));
            self.start_next(now);
        }
    }

    /// 最終目標值（佇列尾 / 進行中 / 已定格）。
    pub fn target_value(&self) -> u32 {
        if let Some(&(value, _)) = self.queue.back() {
            value
        } else if let Some(flip) = &self.active {
            flip.to
        } else {
            self.settled
        }
    }

    #[cfg(test)]
    pub fn settled_value(&self) -> u32 {
        self.settled
    }

    pub fn is_flipping(&mut self, now: Instant) -> bool {
        self.advance(now);
        self.active.is_some()
    }

    /// 目前翻頁序列（進行中 from→to 與待翻目標），供測試驗證規格。
    #[cfg(test)]
    fn sequence(&self) -> Vec<(u32, u32)> {
        let mut seq = Vec::new();
        let mut from = self.settled;
        if let Some(flip) = &self.active {
            seq.push((flip.from, flip.to));
            from = flip.to;
        }
        for &(to, _) in &self.queue {
            seq.push((from, to));
            from = to;
        }
        seq
    }
}

/// 初始翻頁（原版各 Flip 視窗 WindowSourceInitialized，節奏依
/// Sense 影片收緊）：小時先設 h-1、Delay 0.12 翻一頁到 h；分鐘
/// 先設 m-2、Delay 0.08 / Speed 0.85 翻到 m-1，完成後立即再翻
/// 到 m（共兩頁，頁間無停頓）。
pub fn initial_flip_tabs(
    time_format: i32,
    hour24: u32,
    minute: u32,
    now: Instant,
) -> (FlipTabState, FlipTabState) {
    let (hour, _) = display_hour(hour24, time_format);
    let prev_hour = display_hour((hour24 + 23) % 24, time_format).0;
    let hour_tab =
        FlipTabState::new_initial(prev_hour, &[hour], Duration::from_secs_f64(0.12), 1.0, now);
    let minute_tab = FlipTabState::new_initial(
        (minute + 58) % 60,
        &[(minute + 59) % 60, minute],
        Duration::from_secs_f64(0.08),
        0.85,
        now,
    );
    (hour_tab, minute_tab)
}

/// WPF DoubleAnimation Acceleration/DecelerationRatio 的 easing 公式。
pub fn wpf_ease(t: f32, acceleration: f32, deceleration: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let a = acceleration.clamp(0.0, 1.0);
    let d = deceleration.clamp(0.0, 1.0);
    if a + d >= 1.0 {
        return t;
    }
    // WPF 內部以等速段速度正規化：v = 1 / (1 - a/2 - d/2)。
    let v = 1.0 / (1.0 - a / 2.0 - d / 2.0);
    if t < a && a > 0.0 {
        v * t * t / (2.0 * a)
    } else if t > 1.0 - d && d > 0.0 {
        let remaining = 1.0 - t;
        1.0 - v * remaining * remaining / (2.0 * d)
    } else {
        v * (t - a / 2.0)
    }
}

/// FlipClock 全部動畫狀態，由 FlipClockView 持有一個欄位即可。
#[derive(Debug, Clone)]
pub struct AnimState {
    pub hour_tab: FlipTabState,
    pub minute_tab: FlipTabState,
    weather_state: WeatherState,
    demo: Option<DemoWeather>,
    /// 本輪天氣動畫開始時刻（啟動/天氣更新/Demo 時設定，播完即停）。
    fx_started_at: Option<Instant>,
    pub forecast_generation: u64,
    hovered: bool,
    hover_generation: u64,
    pub refreshing: bool,
    flip_demo: bool,
    pub force_details: bool,
    force_refreshing: bool,
}

impl AnimState {
    /// 以指定顯示時間（自訂時區換算後的時/分）建立初始翻頁狀態：
    /// 小時 h-1 翻一頁到 h、分鐘 m-2 連續翻兩頁到 m（原版規格）。
    pub fn new_at(settings: &ClockSettings, hour24: u32, minute: u32) -> Self {
        let (hour_tab, minute_tab) =
            initial_flip_tabs(settings.time_format, hour24, minute, Instant::now());
        let demo = std::env::var("HTCHOME_DEMO")
            .ok()
            .and_then(|s| DemoWeather::parse(&s));
        Self {
            hour_tab,
            minute_tab,
            weather_state: WeatherState::None,
            demo,
            fx_started_at: if demo.is_some() {
                Some(Instant::now())
            } else {
                None
            },
            forecast_generation: 0,
            hovered: false,
            hover_generation: 0,
            refreshing: false,
            flip_demo: std::env::var_os("HTCHOME_FLIP_DEMO").is_some(),
            force_details: std::env::var_os("HTCHOME_FORCE_DETAILS").is_some(),
            force_refreshing: std::env::var_os("HTCHOME_FORCE_REFRESHING").is_some(),
        }
    }

    /// 每秒 timer / render 時呼叫：分鐘變更只翻分鐘一頁；整點時
    /// 小時與分鐘各翻一頁（兩 tab 各自比對目標值，自然達成）。
    /// Demo/Refresh/天氣更新不呼叫此函式以外的翻頁路徑，不會重翻。
    pub fn observe_time(&mut self, hour: u32, minute: u32) {
        let now = Instant::now();
        if self.flip_demo {
            let sec = Local::now().second();
            self.hour_tab.observe_at((sec / 5) % 12 + 1, now);
            self.minute_tab.observe_at(sec % 60, now);
            return;
        }
        self.hour_tab.observe_at(hour, now);
        self.minute_tab.observe_at(minute, now);
    }

    /// 是否有翻頁進行中（供 view 判斷是否請求下一幀）。
    pub fn flip_playing(&mut self) -> bool {
        let now = Instant::now();
        self.hour_tab.is_flipping(now) | self.minute_tab.is_flipping(now)
    }

    /// 天氣更新後呼叫（原版 UpdateWeatherUI → SetWeatherState）：
    /// 重啟天氣動畫、清除 Demo 覆寫，並依 EnableSounds/ShowWeather/
    /// LocationCode 條件播放音效（原版每輪更新都播，非僅狀態變更時）。
    pub fn set_weather_state(&mut self, state: WeatherState, settings: &ClockSettings) {
        self.weather_state = state;
        self.demo = None;
        self.fx_started_at = Some(Instant::now());
        let has_location = settings
            .location_code
            .as_deref()
            .is_some_and(|c| !c.is_empty());
        if settings.enable_sounds && settings.show_weather && has_location {
            play_weather_sound(state);
        }
    }

    /// Demo 觸發（右鍵選單經 SharedState.demo 傳入）：只播動畫、不播音效。
    pub fn start_demo(&mut self, demo: DemoWeather) {
        self.demo = Some(demo);
        self.fx_started_at = Some(Instant::now());
    }

    #[allow(dead_code)] // 目前無清除 Demo 的選單項目；天氣更新會自動清除
    pub fn clear_demo(&mut self) {
        if self.demo.take().is_some() {}
    }

    #[allow(dead_code)] // 右鍵選單勾選狀態用
    pub fn demo(&self) -> Option<DemoWeather> {
        self.demo
    }

    /// 目前應顯示的天氣動畫狀態；Demo 優先，且不受 ShowWeatherAnimation 限制。
    pub fn effective_state(&self, settings: &ClockSettings) -> Option<WeatherState> {
        let state = if let Some(demo) = self.demo {
            demo.state()
        } else if settings.show_weather && settings.show_weather_animation {
            self.weather_state
        } else {
            return None;
        };
        // 播放一次即停：超過該狀態總時長後 overlay 消失，靜止畫面
        // 不留天氣動畫元素遮擋數字/文字。
        match self.fx_started_at {
            Some(started) if started.elapsed() < fx_duration(state) => Some(state),
            _ => None,
        }
    }

    /// 天氣動畫是否正在播放（供 view 判斷是否請求下一幀）。
    pub fn fx_playing(&self, settings: &ClockSettings) -> bool {
        self.effective_state(settings).is_some()
    }

    /// 本輪動畫已播放秒數（雨刷角度等以 render 時間計算的元素用）。
    pub fn fx_elapsed_secs(&self) -> Option<f32> {
        self.fx_started_at
            .map(|started| started.elapsed().as_secs_f32())
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        if hovered != self.hovered {
            self.hovered = hovered;
            self.hover_generation += 1;
        }
    }

    pub fn is_refreshing(&self) -> bool {
        self.refreshing || self.force_refreshing
    }
}

/// 12/24 小時顯示值與 am/pm（原版 TimeFormat 0=12 小時、1=24 小時）。
pub fn display_hour(hour24: u32, time_format: i32) -> (u32, Option<bool>) {
    if time_format == 0 {
        let is_pm = hour24 >= 12;
        let h = hour24 % 12;
        (if h == 0 { 12 } else { h }, Some(is_pm))
    } else {
        (hour24, None)
    }
}

/// 各天氣狀態單次播放總時長（原版粒子 Storyboard 完成後移除；
/// RainCloud 32s 後淡出至 35s 為雨天最長元素，雲最長 12s）。
pub fn fx_duration(state: WeatherState) -> Duration {
    match state {
        WeatherState::Clouds
        | WeatherState::PartlyCloud
        | WeatherState::PartlySunny
        | WeatherState::Wind => Duration::from_secs(12),
        WeatherState::SmallRain | WeatherState::HeavyRain | WeatherState::Storm => {
            Duration::from_secs(36)
        }
        WeatherState::Snow | WeatherState::Fog => Duration::from_secs(6),
        WeatherState::Clear | WeatherState::None => Duration::ZERO,
    }
}

/// 原版 WeatherConverter.ConvertSkyCodeToWeatherState 的逐項對照。
/// （htchome-core 的 sky_code_to_state 分類與原版不同且 default 為 None，
/// 原版 default 為 Clear；本模組不改 core 公開 API，改在此對齊原版，
/// coordinator 整合時可考慮把此表回移 core。）
pub fn weather_state_for_sky_code(sky_code: i32) -> WeatherState {
    match sky_code {
        2 | 4 => WeatherState::PartlySunny,
        3 | 6 | 34 | 35 | 36 | 38 => WeatherState::PartlyCloud,
        7 | 8 => WeatherState::Clouds,
        11 | 37 => WeatherState::Fog,
        12..=14 => WeatherState::SmallRain,
        19..=25 => WeatherState::Snow,
        32 => WeatherState::Wind,
        18 => WeatherState::HeavyRain,
        15..=17 => WeatherState::Storm,
        _ => WeatherState::Clear,
    }
}

/// 天氣狀態 → 音效資產（原版 FlipClock.SetWeatherState；Snow/Fog/Wind
/// 採 Weather widget 對照。sound_cold/sound_hot 原版無任何呼叫點，
/// 僅隨資產複製保留）。
pub fn weather_sound_asset(state: WeatherState) -> Option<&'static str> {
    Some(match state {
        WeatherState::Clouds | WeatherState::PartlyCloud | WeatherState::PartlySunny => {
            "sounds/sound_clouds.wav"
        }
        WeatherState::HeavyRain | WeatherState::SmallRain => "sounds/sound_showers.wav",
        WeatherState::Storm => "sounds/sound_thunder.wav",
        WeatherState::Clear => "sounds/sound_sunny.wav",
        WeatherState::Snow => "sounds/sound_snow.wav",
        WeatherState::Fog => "sounds/sound_fog.wav",
        WeatherState::Wind => "sounds/sound_windy.wav",
        WeatherState::None => return None,
    })
}

/// 播放嵌入的 wav（macOS afplay 子程序 / Windows WinMM PlaySound
/// 直接播放、無子程序不跳終端機；先寫出到暫存快取檔）。
/// 失敗時靜默忽略（原版 SoundPlayer 缺檔亦不阻斷 UI）。
pub fn play_weather_sound(state: WeatherState) {
    let Some(asset) = weather_sound_asset(state) else {
        return;
    };
    let Ok(Some(bytes)) = Assets.load(asset) else {
        return;
    };
    let file_name = asset.rsplit('/').next().unwrap_or("weather.wav");
    let path: PathBuf = std::env::temp_dir()
        .join("htchome-weather-sounds")
        .join(file_name);
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // 先寫暫存再 rename，避免 afplay 讀到半成品。
        let tmp = path.with_extension("wav.tmp");
        if std::fs::write(&tmp, &bytes).is_err() || std::fs::rename(&tmp, &path).is_err() {
            return;
        }
    }
    #[cfg(target_os = "windows")]
    {
        crate::platform::play_wav_file(&path);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("/usr/bin/afplay")
            .arg(&path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

// ---------- 日期格式（.NET DateTime.ToString(format) 子集） ----------

fn weekday_name(weekday: Weekday, language: &str, full: bool) -> &'static str {
    let zh = language.to_ascii_lowercase().starts_with("zh");
    match (weekday, zh, full) {
        (Weekday::Mon, true, false) => "週一",
        (Weekday::Tue, true, false) => "週二",
        (Weekday::Wed, true, false) => "週三",
        (Weekday::Thu, true, false) => "週四",
        (Weekday::Fri, true, false) => "週五",
        (Weekday::Sat, true, false) => "週六",
        (Weekday::Sun, true, false) => "週日",
        (Weekday::Mon, true, true) => "星期一",
        (Weekday::Tue, true, true) => "星期二",
        (Weekday::Wed, true, true) => "星期三",
        (Weekday::Thu, true, true) => "星期四",
        (Weekday::Fri, true, true) => "星期五",
        (Weekday::Sat, true, true) => "星期六",
        (Weekday::Sun, true, true) => "星期日",
        (Weekday::Mon, false, false) => "Mon",
        (Weekday::Tue, false, false) => "Tue",
        (Weekday::Wed, false, false) => "Wed",
        (Weekday::Thu, false, false) => "Thu",
        (Weekday::Fri, false, false) => "Fri",
        (Weekday::Sat, false, false) => "Sat",
        (Weekday::Sun, false, false) => "Sun",
        (Weekday::Mon, false, true) => "Monday",
        (Weekday::Tue, false, true) => "Tuesday",
        (Weekday::Wed, false, true) => "Wednesday",
        (Weekday::Thu, false, true) => "Thursday",
        (Weekday::Fri, false, true) => "Friday",
        (Weekday::Sat, false, true) => "Saturday",
        (Weekday::Sun, false, true) => "Sunday",
    }
}

fn month_name(month: u32, language: &str, full: bool) -> String {
    let zh = language.to_ascii_lowercase().starts_with("zh");
    if zh {
        // .NET zh-TW：MMMM 為「十二月」、MMM 為「12月」。
        let names = [
            "一月",
            "二月",
            "三月",
            "四月",
            "五月",
            "六月",
            "七月",
            "八月",
            "九月",
            "十月",
            "十一月",
            "十二月",
        ];
        if full {
            names[(month - 1) as usize].to_string()
        } else {
            format!("{month}月")
        }
    } else {
        let full_names = [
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
        ];
        let name = full_names[(month - 1) as usize];
        if full {
            name.to_string()
        } else {
            name[..3].to_string()
        }
    }
}

/// 套用 DateFormat 設定（原版預設 "ddd, d MMMM"，.NET 格式字串）。
/// 支援 dddd/ddd/dd/d、MMMM/MMM/MM/M、yyyy/yy、HH/H、hh/h、mm/m、ss/s、tt/t
/// 與單引號字面值；未知字元原樣輸出。
pub fn format_date<Tz: TimeZone>(now: DateTime<Tz>, format: &str, language: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let mut i = 0;
    let run = |i: usize, c: char| -> usize {
        let mut n = 0;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        n
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                out.push(chars[i]);
                i += 1;
            }
            i += 1; // 跳過結尾引號
            continue;
        }
        let n = run(i, c);
        let (hour12, is_pm) = display_hour(now.hour(), 0);
        let is_pm = is_pm.unwrap_or(false);
        match c {
            'd' => match n {
                1 => out.push_str(&now.day().to_string()),
                2 => out.push_str(&format!("{:02}", now.day())),
                3 => out.push_str(weekday_name(now.weekday(), language, false)),
                _ => out.push_str(weekday_name(now.weekday(), language, true)),
            },
            'M' => match n {
                1 => out.push_str(&now.month().to_string()),
                2 => out.push_str(&format!("{:02}", now.month())),
                3 => out.push_str(&month_name(now.month(), language, false)),
                _ => out.push_str(&month_name(now.month(), language, true)),
            },
            'y' => {
                if n >= 4 {
                    out.push_str(&format!("{:04}", now.year()));
                } else {
                    out.push_str(&format!("{:02}", now.year() % 100));
                }
            }
            'H' => {
                if n >= 2 {
                    out.push_str(&format!("{:02}", now.hour()));
                } else {
                    out.push_str(&now.hour().to_string());
                }
            }
            'h' => {
                if n >= 2 {
                    out.push_str(&format!("{hour12:02}"));
                } else {
                    out.push_str(&hour12.to_string());
                }
            }
            'm' => {
                if n >= 2 {
                    out.push_str(&format!("{:02}", now.minute()));
                } else {
                    out.push_str(&now.minute().to_string());
                }
            }
            's' => {
                if n >= 2 {
                    out.push_str(&format!("{:02}", now.second()));
                } else {
                    out.push_str(&now.second().to_string());
                }
            }
            't' => {
                let zh = language.to_ascii_lowercase().starts_with("zh");
                if n >= 2 {
                    out.push_str(match (zh, is_pm) {
                        (true, false) => "上午",
                        (true, true) => "下午",
                        (false, false) => "AM",
                        (false, true) => "PM",
                    });
                } else {
                    out.push_str(if is_pm { "P" } else { "A" });
                }
            }
            _ => {
                for _ in 0..n {
                    out.push(c);
                }
            }
        }
        i += n;
    }
    out
}

// ---------- 單位換算（原版 WeatherConverter） ----------

/// 溫度換算。供應商回傳值已是設定單位（OpenMeteo 以 temperature_unit
/// 參數要求），顯示層不重複換算；此函式供快取/跨單位顯示使用。
#[allow(dead_code)] // 供快取/跨單位顯示，見上方說明
pub fn convert_temperature(value: f64, from: TemperatureScale, to: TemperatureScale) -> f64 {
    match (from, to) {
        (TemperatureScale::Celsius, TemperatureScale::Fahrenheit) => value * 9.0 / 5.0 + 32.0,
        (TemperatureScale::Fahrenheit, TemperatureScale::Celsius) => (value - 32.0) * 5.0 / 9.0,
        _ => value,
    }
}

/// 風速換算（係數與原版 WeatherConverter 相同）。
pub fn convert_wind_speed(value: f64, from: WindSpeedScale, to: WindSpeedScale) -> f64 {
    let kmh = match from {
        WindSpeedScale::Mph => value * 1.609344,
        WindSpeedScale::Kmh => value,
        WindSpeedScale::Ms => value * 3.6,
    };
    match to {
        WindSpeedScale::Mph => kmh * 0.621371192,
        WindSpeedScale::Kmh => kmh,
        WindSpeedScale::Ms => kmh * 0.2777777,
    }
}

/// wind_lvl 圖編號（原版門檻以 km/h 計：<20 / 20–50 / 50–88 / >=88）。
pub fn wind_level(wind_speed: i32, scale: WindSpeedScale) -> u32 {
    let kmh = convert_wind_speed(f64::from(wind_speed), scale, WindSpeedScale::Kmh) as i32;
    if kmh < 20 {
        1
    } else if kmh < 50 {
        2
    } else if kmh < 88 {
        3
    } else {
        4
    }
}

/// humidity_lvl 圖編號（原版門檻：<25 / 25–50 / 50–75 / >=75）。
pub fn humidity_level(humidity: i32) -> u32 {
    if humidity < 25 {
        1
    } else if humidity < 50 {
        2
    } else if humidity < 75 {
        3
    } else {
        4
    }
}

/// 是否顯示附加資訊列（風速/濕度）；原版兩者同開時濕度覆蓋風速。
/// 回傳 Some(true)=濕度、Some(false)=風速、None=不顯示。
pub fn detail_panel(settings: &ClockSettings, force: bool) -> Option<bool> {
    if settings.show_humidity || (force && !settings.show_wind_speed) {
        Some(true)
    } else if settings.show_wind_speed || force {
        Some(false)
    } else {
        None
    }
}

/// 視窗高度（原版：預報展開 280；收合時有附加資訊 210、否則 200）。
/// 展開改 292：內容總高（上邊距 15 + 牌 126 + 天氣區 72 + 預報列 76
/// = 289）超過原版 280，預報溫度列底部會被視窗裁切，故加高 12。
pub fn window_height(settings: &ClockSettings, show_forecast: bool, force_details: bool) -> f32 {
    if show_forecast && settings.show_weather {
        292.0
    } else if detail_panel(settings, force_details).is_some() && settings.show_weather {
        210.0
    } else {
        200.0
    }
}

// ---------- Tooltip ----------

struct TextTooltip {
    text: SharedString,
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgba(0x000000dd))
            .text_color(rgb(0xffffff))
            .text_size(px(13.5))
            .px_2()
            .py_1()
            .rounded(px(4.0))
            .child(self.text.clone())
    }
}

/// GPUI tooltip builder（原版 WPF ToolTip 字串）。
pub fn tooltip_view(text: String) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    move |_window, cx| {
        cx.new(|_| TextTooltip {
            text: text.clone().into(),
        })
        .into()
    }
}

// ---------- FlipTab 渲染（透視 strip 翻頁，依 Sense 影片復刻） ----------

/// FlipTab / Sense4FlipTab 幾何（原版 Controls/*.xaml）：
/// 牌 129x142；FlipTab 數字 48x83、top 25（置中 Margin 0,-9）、
/// 上半 Clip 高 39（y26 起）、下半 Clip Y40 高 43（分隔線 y65）；
/// Sense4 原版數字 51x73；依預覽圖量測放大（見 styles::render_sense4
/// 計算：數字格寬 82.9、圖高 114.9、墨跡佔牌寬 89.2%），
/// 在 design_scale=1.569 的 129x142 設計座標中等效為格寬 52.8、
/// 圖高 73.2、top 30.7、分隔線 y64.6、上/下 Clip 33.9/39.3。
/// 前版誤估 flip_bg 可見牌面為 120.3x132.3（實際量測 alpha>128
/// 為 171x188/197x216，設計座標 112.0x123.6），design_scale=1.46
/// 時可見牌僅 163.5 寬，墨跡 156.5 佔 95.7% 而過大；改以
/// design_scale=1.569 使可見牌 175.7 寬，墨跡佔比回到 89.2%。
struct TabGeometry {
    digit_w: f32,
    digit_h: f32,
    digit_top: f32,
    seam: f32,
    top_clip_h: f32,
    bottom_clip_h: f32,
    digit_offset_x: f32,
    ampm_left: f32,
    ampm_top: f32,
    ampm_w: f32,
    sense4: bool,
}

impl TabGeometry {
    fn new(sense4: bool) -> Self {
        if sense4 {
            Self {
                digit_w: 52.8,
                digit_h: 73.2,
                digit_top: 30.7,
                seam: 64.6,
                top_clip_h: 33.9,
                bottom_clip_h: 39.3,
                digit_offset_x: 0.7,
                ampm_left: 16.4,
                ampm_top: 92.4,
                ampm_w: 17.5,
                sense4,
            }
        } else {
            Self {
                digit_w: 48.0,
                digit_h: 83.0,
                digit_top: 25.0,
                seam: 65.0,
                top_clip_h: 39.0,
                bottom_clip_h: 43.0,
                digit_offset_x: 0.0,
                ampm_left: 18.0,
                ampm_top: 96.0,
                ampm_w: 20.0,
                sense4,
            }
        }
    }

    fn digit_path(&self, digit: u32) -> String {
        if self.sense4 {
            format!("clock-styles/sense4/digits/{digit}.png")
        } else {
            format!("flip/digits/{digit}.png")
        }
    }

    fn digits_left(&self, hide_left: bool) -> f32 {
        self.digit_offset_x
            + if hide_left {
                (129.0 - self.digit_w) / 2.0
            } else {
                (129.0 - self.digit_w * 2.0) / 2.0
            }
    }
}

fn digit_img(geom: &TabGeometry, digit: u32, sx: f32, sy: f32) -> gpui::Img {
    let path = geom.digit_path(digit);
    // 淺色乳白玻璃葉片配原版深色數字（參考圖），不反色。
    let image = img(SharedString::from(path));
    image
        .w(gpui::px(geom.digit_w * sx))
        .h(gpui::px(geom.digit_h * sy))
        .object_fit(ObjectFit::Fill)
}

/// 數字對（原版 BgLeftDigit/BgRightDigit；12 小時制個位數時隱藏左位並置中，
/// 對應 Flip() 的 BgLeftDigitGrid Collapsed 與 Translate X 0.285）。
fn digit_pair(geom: &TabGeometry, value: u32, hide_left: bool, sx: f32, sy: f32) -> Div {
    let mut row = div().flex();
    if !hide_left {
        row = row.child(digit_img(geom, value / 10, sx, sy));
    }
    row.child(digit_img(geom, value % 10, sx, sy))
}

/// 數字對的半部裁切（原版 Clip Rect：上半高 top_clip_h、下半高 43）。
/// sx/sy 分開供翻頁 strip 透視投影（寬放大、高度依投影壓縮）。
fn digit_half(
    geom: &TabGeometry,
    value: u32,
    hide_left: bool,
    top_half: bool,
    sx: f32,
    sy: f32,
) -> Div {
    let (height, offset) = if top_half {
        (geom.top_clip_h, 0.0)
    } else {
        (geom.bottom_clip_h, -(geom.seam - geom.digit_top))
    };
    div()
        .w(gpui::px(
            if hide_left {
                geom.digit_w
            } else {
                geom.digit_w * 2.0
            } * sx,
        ))
        .h(gpui::px(height * sy))
        .overflow_hidden()
        .child(digit_pair(geom, value, hide_left, sx, sy).mt(gpui::px(offset * sy)))
}

/// 翻頁牌面/底版材質。Classic 為原版 flip_bg/黑底；
/// Glass 為新增樣式（GlassFlipClock /
/// GlassWideFlipClock）：版面幾何與 Sense4/Sense4Wide
/// 完全相同，只換材質。依使用者 2026-12-19 提供的 HTC
/// Sense 經典玻璃時鐘參考圖量測（272x453）：底版近乎透明
/// （背景藍天/太陽直接透出，僅細亮邊框與極淡白漸層），
/// 葉片乳白半透明毛玻璃（上半近白 251-255、近鉸鏈約
/// 237、鉸鏈亮線 255、下半頂 248-255 漸至底部 197-206），
/// 數字近黑（17-28）。GPUI 0.3.0 無 backdrop blur/折射，
/// 以半透明漸層+邊緣高光近似，不宣稱真模糊。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardMaterial {
    #[default]
    Classic,
    Glass,
    /// 真玻璃底版（HyperGlass 系列）：葉片同 Glass 自繪，
    /// 底版由平台原生玻璃 view 繪製（macOS NSGlassEffectView），
    /// 不可用時 fallback Glass 自繪底版。
    HyperGlass,
}

/// Liquid Glass 底版/牌面共用渲染（設計座標，scale 已含
/// Widget Size 與 design_scale）。`leaf` 為翻頁牌面：乳白
/// 半透明毛玻璃（上亮下灰）；底版近乎透明淺玻璃（淡白
/// 漸層+細亮邊框+頂部高光，桌面背景透出），底部加極淡
/// 深藍 tint 幫助白字在彩色背景可讀（GPUI 無文字陰影）。
/// 底版輕微投影（Sense4/Sense4Wide/Glass 四樣式共用，
/// 使用者 2026-12-19 要求）：擴散範圍控制在約 2 設計單位
/// （offset 1 + blur 2），接近視窗邊緣處陰影完整淡出、不被
/// 裁切、無邊界感；範圍小故 alpha 略提高維持存在感。GPUI
/// box-shadow 依元素圓角形狀模糊，不會在四角露出灰角
/// （假投影層的舊問題）。
pub fn panel_shadow(scale: f32) -> Vec<BoxShadow> {
    vec![
        BoxShadow::new(
            gpui::px(0.0),
            gpui::px(1.0 * scale),
            // 顏色加深（使用者 2026-12-19）：alpha
            // 0x59 -> 0x80，擴散範圍不變。
            rgba(0x00000080).into(),
        )
        .blur_radius(gpui::px(2.0 * scale)),
    ]
}

pub fn glass_panel(
    scale: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
    leaf: bool,
) -> Div {
    let px = move |v: f32| gpui::px(v * scale);
    if leaf {
        // 乳白毛玻璃：垂直漸層上半近白、下半漸灰（量測
        // 251 -> 237 -> 鉸鏈 255 -> 248 -> 底部約 200），
        // alpha 約 0.88-0.94 保留半透明感；斜向光澤帶在
        // 上半，底部內陰影營造厚度，外加柔和投影層。
        return div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            // 投影（參考圖葉片柔和落影）：GPUI box-shadow 依
            // 圓角形狀模糊；前版偏移假投影層在四角露出灰角
            // （使用者截圖），已移除。
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .overflow_hidden()
                    // 僅底部落影（使用者 2026-12-19：四角清除
                    // 乾淨 + 葉片底部加陰影）：負 spread 抵銷
                    // blur 的左右擴散（側邊擴散 = blur+spread
                    // = 0），offset 向下使上緣陰影藏在葉片後，
                    // 僅底部露出約 4 設計單位落影並向圓角淡出；
                    // 上角/左右外 alpha 恆為 0，不重蹈灰角。
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(1.6), rgba(0x0a1a2a2e).into())
                            .blur_radius(px(1.3))
                            .spread_radius(px(-1.3)),
                    ])
                    .border_1()
                    .border_color(rgba(0xf4f8fc66))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0xfffffff2), 0.0),
                        linear_color_stop(rgba(0xd8dde2e6), 1.0),
                    ))
                    // 下半灰化：鉸鏈以下漸至底部約 #c8ccce。
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgba(0x5a646e00), 0.48),
                        linear_color_stop(rgba(0x5a646e4d), 1.0),
                    )))
                    // 上半光澤：左上亮、向右下消散（參考圖上半反光）。
                    .child(div().absolute().inset_0().bg(linear_gradient(
                        118.0,
                        linear_color_stop(rgba(0xffffff59), 0.0),
                        linear_color_stop(rgba(0xffffff00), 0.5),
                    )))
                    // 頂緣亮線。
                    .child(
                        div()
                            .absolute()
                            .left(px(radius))
                            .right(px(radius))
                            .top(px(0.0))
                            .h(px(1.2))
                            .bg(rgba(0xffffff99)),
                    ),
            );
    }
    // 底版：近乎透明（alpha 0.08-0.16 白漸層），背景透出；
    // 細邊框（參考圖若有似無；淡藍灰 #dcebf8@59 約 35%、
    // 頂部高光 #eaf2fa@66，依使用者回饋柔和化，避免生硬亮白描邊）。
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .rounded(px(radius))
        .overflow_hidden()
        .shadow(panel_shadow(scale))
        .border_1()
        .border_color(rgba(0xdcebf859))
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0xffffff29), 0.0),
            linear_color_stop(rgba(0xffffff14), 1.0),
        ))
        // 陰影只套底版外圈（panel_shadow，使用者 2026-12-19）：
        // 底版中間不加 tint/內部陰影層。
        // 斜向微光澤。
        .child(div().absolute().inset_0().bg(linear_gradient(
            118.0,
            linear_color_stop(rgba(0xffffff1f), 0.0),
            linear_color_stop(rgba(0xffffff00), 0.55),
        )))
        // 頂緣亮線。
        .child(
            div()
                .absolute()
                .left(px(radius))
                .right(px(radius))
                .top(px(0.0))
                .h(px(1.2))
                .bg(rgba(0xeaf2fa66)),
        )
}

/// 渲染一個 FlipTab（含翻頁動畫）。相位由狀態機以目前時間計算
/// （display link 每幀重繪），不依賴 GPUI 動畫元素狀態，hover/選單等
/// 祖先元素變化不會讓翻頁重啟或顯示錯誤值。
pub fn flip_tab(
    tab: &mut FlipTabState,
    sense4: bool,
    show_ampm: Option<bool>,
    scale: f32,
) -> AnyElement {
    flip_tab_scaled(tab, sense4, show_ampm, scale, 1.0, CardMaterial::Classic)
}

/// 轉軸幾何（設計座標，129x142 牌面）：原版 Divider Width=112
/// 置中、Margin 左 1，可見牌面約 9.2..121.2，轉軸橫貫之。
pub(crate) const DIVIDER_LEFT: f32 = 9.5;
pub(crate) const DIVIDER_W: f32 = 112.0;
pub(crate) const DIVIDER_H: f32 = 2.0;

/// 同 [`flip_tab`]，但整張牌（129x142 幾何、數字、葉片、am/pm）再乘上
/// `design_scale`。Sense4 依預覽圖比例放大牌面時使用（可見牌寬
/// 175.7，design_scale = 1.569，flip_bg 可見牌面佔設計圖
/// 112.0x123.6）；翻頁狀態機不變。
pub fn flip_tab_scaled(
    tab: &mut FlipTabState,
    sense4: bool,
    show_ampm: Option<bool>,
    scale: f32,
    design_scale: f32,
    material: CardMaterial,
) -> AnyElement {
    // 葉片一律與 Sense4 一致（原版 flip_bg）：Glass 系列
    // 依使用者 2026-12-19 指示，HyperGlass 葉片真玻璃試做
    // 已撤回（翻頁太醜），真玻璃只套底版。
    let glass = false;
    let _ = material;
    let scale = scale * design_scale;
    let px = move |v: f32| gpui::px(v * scale);
    let geom = TabGeometry::new(sense4);
    let now = Instant::now();
    tab.advance(now);
    let (from, to, angle) = match &tab.active {
        Some(flip) => (flip.from, flip.to, Some(flip.angle_at(now))),
        None => (tab.settled, tab.settled, None),
    };
    let hide_left = show_ampm.is_some() && to / 10 == 0;
    let digits_left = geom.digits_left(hide_left);
    let seam = geom.seam;

    // 靜態底層：上半為新值、下半為舊值（原版 Flip 時只換 Top 圖，
    // Bottom 圖在 FlipAnimCompleted 才換；下半葉展開後覆蓋舊值）。
    let mut element = div().relative().w(px(129.0)).h(px(142.0));
    element = if glass {
        element.child(glass_panel(scale, 9.2, 5.9, 112.0, 123.6, 11.0, true))
    } else {
        element.child(
            img("flip/flip_bg.png")
                .absolute()
                .inset_0()
                .w(px(129.0))
                .h(px(142.0))
                .object_fit(ObjectFit::Fill),
        )
    };
    element = element
        .child(
            digit_half(&geom, to, hide_left, true, scale, scale)
                .absolute()
                .left(px(digits_left))
                .top(px(seam - geom.top_clip_h)),
        )
        .child(
            digit_half(&geom, from, hide_left, false, scale, scale)
                .absolute()
                .left(px(digits_left))
                .top(px(seam)),
        );

    if let Some(theta) = angle {
        // 透視 strip 葉片：葉片寬 111、left 9（原版 Viewport3D
        // 111x54 Margin 0,10），切 24 條水平 strip，每條依
        // rotateX 角度透視投影（自由邊放大成梯形）+ 角度明暗。
        // theta<90 度為正面（舊值上半），>90 度為背面（新值下半）。
        let top_half = theta < std::f32::consts::FRAC_PI_2;
        let leaf_h = if top_half {
            geom.top_clip_h
        } else {
            geom.bottom_clip_h
        };
        let value = if top_half { from } else { to };
        let sin = theta.sin();
        // 落下前下半投影 + 鉸鏈陰影：葉片越接近水平、投影越深，
        // 落地後隨彈跳收斂消失。
        let cast_h = (flip_project_y(leaf_h, theta).max(0.0) + 8.0 * sin).min(geom.bottom_clip_h);
        if cast_h > 0.5 && sin > 0.02 {
            element = element.child(
                div()
                    .absolute()
                    .left(px(9.0))
                    .top(px(seam))
                    .w(px(111.0))
                    .h(px(cast_h))
                    .bg(rgb(0x000000))
                    .opacity(0.20 * sin),
            );
        }
        // strip 投影重疊 1.5px：像素取整縫隙由下一條 strip 的
        // 相同來源列覆蓋，不露出靜態舊數字（破圖修正）。
        let strips = flip_strip_geometry(leaf_h, theta, 1.5 / scale);
        for (i, strip_geom) in strips.iter().enumerate() {
            let height = strip_geom.height;
            if height < 0.1 {
                continue;
            }
            let wscale = strip_geom.wscale;
            let strip_w = 111.0 * wscale;
            let left = 64.5 - strip_w / 2.0;
            let sy = strip_geom.sy;
            // strip 在葉片內容座標中的來源偏移（上半葉內容由
            // seam-leaf_h 起算，s 越大越靠內容頂端；含重疊延伸列）。
            let src_offset = if top_half {
                leaf_h - strip_geom.s1
            } else {
                strip_geom.s0
            };
            let bg_top = if top_half { seam - leaf_h } else { seam };
            // 明暗：上半翻起漸暗、下半展開由暗漸亮，自由邊最暗。
            let shade =
                0.42 * sin * (0.55 + 0.45 * (strip_geom.s0 + strip_geom.base_s1) / (2.0 * leaf_h));
            let mut strip = div()
                .absolute()
                .left(px(left))
                .top(px(seam + strip_geom.y_top))
                .w(px(strip_w))
                .h(px(height))
                .overflow_hidden();
            // 自由邊 strip 以葉片圓角裁切（使用者 2026-12-19：
            // 四角清除乾淨）：明暗/鏡面覆蓋層為方角矩形，
            // 不裁切會在翻動葉片兩角露出灰角。
            if i == FLIP_STRIPS - 1 {
                strip = if top_half {
                    strip.rounded_t(px(11.0 * wscale))
                } else {
                    strip.rounded_b(px(11.0 * wscale))
                };
            }
            let mut strip = strip
                .child(
                    div()
                        .absolute()
                        .left(px(0.0))
                        .top(px(-src_offset * sy))
                        .w(px(strip_w))
                        .h(px(leaf_h * sy))
                        .overflow_hidden()
                        .child(if glass {
                            // 玻璃葉片切片：與靜止牌面同一漸層，
                            // 依 strip 來源位置偏移對齊，翻動時
                            // 明暗/光澤連貫；圓角僅在牌上下緣
                            // 露出，其餘被 strip 裁切。
                            div()
                                .absolute()
                                .left(px(0.2 * wscale))
                                .top(px((5.9 - bg_top) * sy))
                                .w(px(112.0 * wscale))
                                .h(px(123.6 * sy))
                                .rounded(px(11.0 * wscale))
                                .overflow_hidden()
                                .bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0xfffffff2), 0.0),
                                    linear_color_stop(rgba(0xd8dde2e6), 1.0),
                                ))
                                .child(div().absolute().inset_0().bg(linear_gradient(
                                    118.0,
                                    linear_color_stop(rgba(0xffffff59), 0.0),
                                    linear_color_stop(rgba(0xffffff00), 0.55),
                                )))
                                .into_any_element()
                        } else {
                            img("flip/flip_bg.png")
                                .absolute()
                                .left(px(-9.0 * wscale))
                                .top(px(-bg_top * sy))
                                .w(px(129.0 * wscale))
                                .h(px(142.0 * sy))
                                .object_fit(ObjectFit::Fill)
                                .into_any_element()
                        })
                        .child(
                            digit_half(
                                &geom,
                                value,
                                hide_left,
                                top_half,
                                scale * wscale,
                                scale * sy,
                            )
                            .absolute()
                            .left(px((digits_left - 9.0) * wscale))
                            .top(px(0.0)),
                        ),
                )
                // 明暗只覆蓋非重疊區，重疊區由下一條 strip 內容
                // 覆蓋，避免雙重變暗形成暗縫。
                .child(
                    div()
                        .absolute()
                        .left(px(1.0))
                        .top(px(strip_geom.shade_top))
                        .w(px(strip_w - 2.0))
                        .h(px(strip_geom.base_height))
                        .bg(rgb(0x000000))
                        .opacity(shade),
                );
            if glass {
                // 玻璃鏡面反射：葉片轉動時光澤掃過，sin 越大
                // （越接近水平）越亮；只覆非重疊區避免雙重疊加。
                let specular = (0.02 + 0.12 * sin)
                    * (0.45 + 0.55 * (strip_geom.s0 + strip_geom.base_s1) / (2.0 * leaf_h));
                strip = strip.child(
                    div()
                        .absolute()
                        .left(px(1.0))
                        .top(px(strip_geom.shade_top))
                        .w(px(strip_w - 2.0))
                        .h(px(strip_geom.base_height))
                        .bg(rgb(0xffffff))
                        .opacity(specular),
                );
            }
            // 自由邊高光（最外側 strip 的外緣 1.2 設計單位）。
            if i == FLIP_STRIPS - 1 && sin > 0.05 {
                let highlight = div()
                    .absolute()
                    .left(px(0.0))
                    .w(px(strip_w))
                    .h(px(1.2))
                    .bg(rgb(0xffffff))
                    .opacity(if glass { 0.65 * sin } else { 0.35 * sin });
                strip = strip.child(if top_half {
                    highlight.top(px(0.0))
                } else {
                    highlight.bottom(px(0.0))
                });
            }
            element = element.child(strip);
        }
        // 鉸鏈陰影線。
        element = element.child(
            div()
                .absolute()
                .left(px(9.0))
                .top(px(seam - 0.75))
                .w(px(111.0))
                .h(px(1.5))
                .bg(rgb(0x000000))
                .opacity(0.22 + 0.30 * sin),
        );
        if glass {
            // 玻璃鉸鏈亮線：與葉片邊緣高光協調。
            element = element.child(
                div()
                    .absolute()
                    .left(px(9.2))
                    .top(px(seam - 1.5))
                    .w(px(112.0))
                    .h(px(1.0))
                    .bg(rgb(0xffffff))
                    .opacity(0.30 + 0.25 * sin),
            );
        }
    } else if glass {
        // 靜止玻璃牌鉸鏈：上亮線 + 下暗線，標示上下葉分界。
        element = element
            .child(
                div()
                    .absolute()
                    .left(px(9.2))
                    .top(px(seam - 1.0))
                    .w(px(112.0))
                    .h(px(1.0))
                    .bg(rgb(0xffffff))
                    .opacity(0.55),
            )
            .child(
                div()
                    .absolute()
                    .left(px(9.2))
                    .top(px(seam))
                    .w(px(112.0))
                    .h(px(1.0))
                    .bg(rgb(0x000000))
                    .opacity(0.18),
            );
    }

    if !sense4 {
        // 轉軸（原版 FlipTab Divider Width=112、置中 Margin 左 1）：
        // 必須同時指定寬高並 Fill。只給寬度時 GPUI 以資產
        // intrinsic 邏輯尺寸（171x2 / 2 = 85.5）繪製，轉軸只剩
        // 中段約 86 寬（使用者截圖量測 60..145），未橫貫可見
        // 牌面（約 9.2..121.2）。left 9.5 + 寬 112 橫貫牌面，
        // 中心對齊 seam。
        element = element.child(
            img("flip/divider.png")
                .absolute()
                .top(px(seam - DIVIDER_H / 2.0))
                .left(px(DIVIDER_LEFT))
                .w(px(DIVIDER_W))
                .h(px(DIVIDER_H))
                .object_fit(ObjectFit::Fill),
        );
    }
    if let Some(is_pm) = show_ampm {
        // am/pm 資產 32x16，同樣須給高度，否則以 intrinsic
        // 邏輯尺寸（16x8）繪製而非原版寬 20。
        let ampm_path = if is_pm { "flip/pm.png" } else { "flip/am.png" };
        let ampm_image = img(ampm_path);
        element = element.child(
            ampm_image
                .absolute()
                .left(px(geom.ampm_left))
                .top(px(geom.ampm_top))
                .w(px(geom.ampm_w))
                .h(px(geom.ampm_w / 2.0))
                .object_fit(ObjectFit::Fill),
        );
    }
    element.into_any_element()
}

// ---------- 天氣動畫 overlay ----------

/// 確定性偽隨機（原版以 Random(seed) 產生位置/時長；此處以 hash 固定，
/// 避免每次 render 跳動）。
fn rand01(seed: u64) -> f32 {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 32;
    (x % 10_000) as f32 / 10_000.0
}

/// 雲 sprite 羽化圖：雲資產可見範圍幾乎貼齊 256 圖左右邊
/// （實測 bbox x3..253、y0..187），直接顯示時 sprite 矩形邊界
/// 與 overlay overflow_hidden 裁切造成硬切截斷感。執行期把
/// alpha 乘上邊緣羽化遮罩（左右/上 22%、下 30% 漸層淡出），
/// 雲邊自然消散；結果快取。失敗時退回原始資產路徑圖。
fn feathered_cloud_image(image: u32) -> Option<Arc<RenderImage>> {
    static CACHE: Mutex<Option<HashMap<u32, Arc<RenderImage>>>> = Mutex::new(None);
    if let Ok(mut cache) = CACHE.lock() {
        let cache = cache.get_or_insert_with(HashMap::new);
        if let Some(img) = cache.get(&image) {
            return Some(img.clone());
        }
    }
    let bytes = Assets.load(&format!("weather/cloud_{image}.png")).ok()??;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
    let mut rgba = decoded.to_rgba8();
    let (w, h) = rgba.dimensions();
    let smooth = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    for y in 0..h {
        for x in 0..w {
            let fx =
                smooth((x as f32 / (w as f32 * 0.22)).min((w - 1 - x) as f32 / (w as f32 * 0.22)));
            let fy_top = smooth(y as f32 / (h as f32 * 0.22));
            let fy_bottom = smooth((h - 1 - y) as f32 / (h as f32 * 0.30));
            let mask = fx * fy_top.min(fy_bottom);
            let pixel = rgba.get_pixel_mut(x, y);
            pixel.0[3] = (pixel.0[3] as f32 * mask) as u8;
            pixel.0.swap(0, 2); // RenderImage 為 BGRA
        }
    }
    let frame = image::Frame::new(rgba);
    let img = Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(frame, 1)));
    if let Ok(mut cache) = CACHE.lock() {
        cache
            .get_or_insert_with(HashMap::new)
            .insert(image, img.clone());
    }
    Some(img)
}

fn cloud_img(image: u32, side: gpui::Pixels) -> AnyElement {
    match feathered_cloud_image(image) {
        Some(image) => img(image).w(side).h(side).into_any_element(),
        None => img(SharedString::from(format!("weather/cloud_{image}.png")))
            .w(side)
            .h(side)
            .into_any_element(),
    }
}

fn cloud_particle(index: usize, elapsed: f32, fast: bool, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    let seed = index as u64 + 1;
    let image = 1 + (rand01(seed * 7) * 8.0) as u32 % 8;
    // 原版 Cloud：256 圖 Scale 0.5、RenderTransformOrigin 0.5，Canvas.Top
    // 隨機 -50..22、Canvas.Left 0→300；WeatherFxHost 在視窗座標
    // (0,15)，視覺位置需加中心縮放偏移與 host 的 y=15。元素
    // 放大 25%（128→160）後中心偏移由 64 改 48，雲心位置不變。
    let top = 15.0 - 50.0 + rand01(seed * 13) * 72.0 + 48.0;
    let duration = if fast {
        2.5 + rand01(seed * 17) * 3.0
    } else {
        5.0 + rand01(seed * 17) * 7.0
    };
    // 相位錯開：每朵雲以不同進度起步，畫面一開始就有多朵雲
    // 分佈在不同位置（原版 5 朵同起點，初期擠成兩團、顯得稀疏）。
    let phase = rand01(seed * 23) * 0.55;
    let p = (phase + elapsed / duration * (1.0 - phase)).clamp(0.0, 1.0);
    let fade_in = (elapsed / 0.3).clamp(0.0, 1.0);
    let fade_out = ((duration - elapsed) / 1.0).clamp(0.0, 1.0);
    div()
        .absolute()
        .left(px_x(-32.0 + 404.0 * p))
        .top(px_y(top))
        // 雲量增加後單朵 opacity 上限 0.85，疊層有層次但不長時間
        // 遮住數字（單次播放、播完消失不變）。
        .opacity(if elapsed >= duration {
            0.0
        } else {
            0.85 * fade_in.min(fade_out)
        })
        .child(cloud_img(image, px_size(128.0)))
        .into_any_element()
}

fn raindrop_particle(index: usize, elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    let seed = index as u64 + 1;
    let left = PARTICLE_X_RANGE.0 + rand01(seed * 31) * (PARTICLE_X_RANGE.1 - PARTICLE_X_RANGE.0);
    let fall = 0.9 + rand01(seed * 37) * 0.5;
    // 原版 Raindrop begintime = 2500 + i*100 ms、Canvas.Top 50→300
    // （host y=15，視窗座標 65→315），依使用者規格單次序列落下一次。
    let delay = 2.5 + index as f32 * 0.1;
    let p = ((elapsed - delay) / fall).clamp(0.0, 1.0);
    div()
        .absolute()
        .left(px_x(left))
        .top(px_y(20.0 + 260.0 * p))
        .opacity(if elapsed < delay || p >= 1.0 {
            0.0
        } else {
            0.7
        })
        .child(
            img("weather/rain_fall.png")
                .w(px_size(3.0))
                .h(px_size(25.0)),
        )
        .into_any_element()
}

fn layer_drop_particle(index: usize, elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    let seed = index as u64 + 1;
    let image = 1 + index % 7;
    let left = PARTICLE_X_RANGE.0 + rand01(seed * 43) * (PARTICLE_X_RANGE.1 - PARTICLE_X_RANGE.0);
    let start_top = rand01(seed * 47) * 220.0;
    let fall = 7.0 + rand01(seed * 53) * 2.5;
    let delay = 1.0 + rand01(seed * 59) * 4.0 + index as f32;
    let p = ((elapsed - delay) / fall).clamp(0.0, 1.0);
    div()
        .absolute()
        .left(px_x(left))
        .top(px_y(start_top + (270.0 - start_top) * p))
        .opacity(if elapsed < delay {
            0.0
        } else {
            (p * 10.0).clamp(0.0, 1.0) * (1.0 - p).clamp(0.0, 1.0)
        })
        .child(
            img(SharedString::from(format!("weather/layer_drop{image}.png")))
                .w(px_size(18.0))
                .h(px_size(30.0)),
        )
        .into_any_element()
}

fn rain_cloud(direction: usize, elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    // 原版 RainCloud：cloud_4（左）/ cloud_8（右）、256 圖 Scale 0.7、
    // RenderTransformOrigin 0.5、Canvas.Top -50；元素放大 25%
    // （179→224）後視覺偏移 (256-224)/2 = 16，另加 host y=15，
    // 雲心位置不變。
    // 1.2s 後淡入至 0.95 並橫移，32s 後移出淡出。
    let (image, from_left, to_left, out_left) = match direction {
        0 => (4, 30.0, 0.0, -70.0),
        1 => (8, 290.0, 320.0, 400.0),
        // 中央第三朵（密度補強，略小且較淡，見下方 opacity 係數）。
        _ => (6, 175.0, 160.0, 90.0),
    };
    let t = elapsed;
    let (size_factor, opacity_factor) = if direction == 2 {
        (0.8, 0.75)
    } else {
        (1.0, 1.0)
    };
    let (left, opacity) = if t < 1.2 {
        (from_left, 0.0)
    } else if t < 32.0 {
        let p = ((t - 1.2) / 0.8).clamp(0.0, 1.0);
        let fade = ((t - 1.2) / 0.3).clamp(0.0, 1.0);
        (
            from_left + (to_left - from_left) * p,
            0.95 * opacity_factor * fade,
        )
    } else if t < 35.0 {
        let p = ((t - 32.0) / 3.5).clamp(0.0, 1.0);
        let fade = 1.0 - ((t - 33.0) / 0.5).clamp(0.0, 1.0);
        (
            to_left + (out_left - to_left) * p,
            0.95 * opacity_factor * fade,
        )
    } else {
        (out_left, 0.0)
    };
    div()
        .absolute()
        .left(px_x(left))
        .top(px_y(15.0 - 50.0 + 16.0))
        .opacity(opacity)
        .child(cloud_img(image, px_size(179.0 * size_factor)))
        .into_any_element()
}

fn snowflake_particle(index: usize, elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    let seed = index as u64 + 1;
    let image = 1 + index % 5;
    let left = PARTICLE_X_RANGE.0 + rand01(seed * 61) * (PARTICLE_X_RANGE.1 - PARTICLE_X_RANGE.0);
    let size = 12.0 + rand01(seed * 67) * 16.0;
    let fall = 3.5 + rand01(seed * 71) * 1.0;
    let delay = rand01(seed * 73) * 1.5;
    let sway = 10.0 + rand01(seed * 79) * 20.0;
    let p = ((elapsed - delay) / fall).clamp(0.0, 1.0);
    let fade = if elapsed < delay {
        0.0
    } else if p < 0.7 {
        1.0
    } else {
        1.0 - (p - 0.7) / 0.3
    };
    div()
        .absolute()
        .left(px_x(left + (p * std::f32::consts::TAU).sin() * sway))
        .top(px_y(20.0 + 260.0 * p))
        .opacity(fade.clamp(0.0, 1.0))
        .child(
            img(SharedString::from(format!("weather/snowflake{image}.png")))
                .w(px_size(size))
                .h(px_size(size)),
        )
        .into_any_element()
}

/// 原版 Lightning keyframe opacity（0.56s 內 9 個 keyframe）。
fn lightning_opacity(t: f32) -> f32 {
    const KEYS: [(f32, f32); 9] = [
        (0.00, 0.0),
        (0.07, 0.7),
        (0.14, 0.5),
        (0.21, 1.0),
        (0.28, 0.7),
        (0.35, 0.8),
        (0.42, 0.7),
        (0.49, 0.5),
        (0.56, 0.0),
    ];
    if !(0.0..=0.56).contains(&t) {
        return 0.0;
    }
    for pair in KEYS.windows(2) {
        let (t0, v0) = pair[0];
        let (t1, v1) = pair[1];
        if t >= t0 && t <= t1 {
            return v0 + (v1 - v0) * (t - t0) / (t1 - t0);
        }
    }
    0.0
}

fn lightning_bolt(index: usize, elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    // 原版兩道閃電：Canvas Left 120/270、Top 55（host y=15 → 70）、
    // 128x128、延遲 3–5.5s + seed*1s。
    let seed = index as u64 + 1;
    let image = 1 + (rand01(seed * 83) * 3.0) as u32 % 3;
    // 元素放大 25%（128→160），left/top 各減 16 保持中心不變。
    let left = if index == 0 { 44.0 } else { 294.0 };
    let delay = 3.0 + rand01(seed * 89) * 2.5 + seed as f32;
    div()
        .absolute()
        .left(px_x(left))
        .top(px_y(24.0))
        .opacity(lightning_opacity(elapsed - delay))
        .child(
            img(SharedString::from(format!(
                "weather/lightning_0{image}.png"
            )))
            .w(px_size(128.0))
            .h(px_size(128.0)),
        )
        .into_any_element()
}

fn lightning_flash(elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        size: size_scale,
        off_x,
        off_y,
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    let px_size = move |v: f32| gpui::px(v * size_scale);
    // 原版 LightningBg1/2：白色圓角矩形覆蓋主體（Grid Margin 1,0,1,0，
    // 視窗座標 x101 y15 w298 h185），opacity 同 keyframe。
    let delay = 3.0 + rand01(89) * 2.5 + 1.0;
    div()
        .absolute()
        .left(px_x(0.0))
        .top(px_y(0.0))
        .w(gpui::px(500.0 * pos_x))
        .h(gpui::px(280.0 * pos_y))
        .rounded(px_size(12.0))
        .bg(rgb(0xffffff))
        .opacity(lightning_opacity(elapsed - delay) * 0.8)
        .into_any_element()
}

fn rain_streaks(elapsed: f32, scales: OverlayScales) -> AnyElement {
    let OverlayScales {
        pos_x,
        pos_y,
        off_x,
        off_y,
        ..
    } = scales;
    let px_x = move |v: f32| gpui::px(v * pos_x + off_x);
    let px_y = move |v: f32| gpui::px(v * pos_y + off_y);
    // 原版 RainWiper 的 Streaks：控制項 Canvas.Left=100、host y=15，
    // Grid Margin 5,40 → 視窗座標 (105,55)，295x210、opacity 0.5。
    let t = elapsed;
    let opacity = if t < 8.1 {
        0.0
    } else if t < 8.55 {
        0.5 * (t - 8.1) / 0.45
    } else if t < 9.2 {
        0.5
    } else if t < 9.5 {
        0.5 * (1.0 - (t - 9.2) / 0.3)
    } else {
        0.0
    };
    div()
        .absolute()
        .left(px_x(0.0))
        .top(px_y(30.0))
        .opacity(opacity)
        .child(
            img("weather/raindrop_streaks.png")
                .w(gpui::px(500.0 * pos_x))
                .h(gpui::px(240.0 * pos_y))
                .object_fit(ObjectFit::Fill),
        )
        .into_any_element()
}

/// 雨刷本體（原版 RainWiper.xaml：Wiper 圖 40x270、RenderTransformOrigin
/// 0.5,0、Translate Y=-20、Canvas.Left=100；Rotation 170→-170、0.8s
/// AutoReverse、BeginTime 8s，CurrentState Active 時 Opacity=1）。
/// GPUI img 無旋轉，比照類比指針以軟體預旋轉成 540x540 方圖
/// （樞紐在方圖中心、刷臂向下 270），角度量化 2 度並快取。
fn rotated_wiper_image(angle_degrees: f32) -> Option<Arc<RenderImage>> {
    static CACHE: Mutex<Option<HashMap<i32, Arc<RenderImage>>>> = Mutex::new(None);
    let key = (angle_degrees / 2.0).round() as i32;
    if let Ok(mut cache) = CACHE.lock() {
        let cache = cache.get_or_insert_with(HashMap::new);
        if let Some(image) = cache.get(&key) {
            return Some(image.clone());
        }
    }
    let bytes = Assets.load("weather/rain_wiper.png").ok()??;
    let decoded = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?;
    let source = decoded.to_rgba8();
    let (src_w, src_h) = source.dimensions();
    // 方圖邊長 540（顯示尺寸），2 倍解析度供 Retina。
    let side = 1080u32;
    let mut canvas = image::RgbaImage::new(side, side);
    let angle = (key * 2) as f32;
    let (sin, cos) = angle.to_radians().sin_cos();
    let center = side as f32 / 2.0;
    // 未旋轉時刷臂矩形（方圖座標）：寬 80（顯示 40 的 2 倍）、
    // x 置中、y 由中心向下 540（顯示 270 的 2 倍）。
    for y in 0..side {
        for x in 0..side {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            // 逆旋轉回未旋轉座標（WPF 角度順時針為正、y 向下）。
            let ux = dx * cos + dy * sin;
            let uy = -dx * sin + dy * cos;
            if !(-40.0..40.0).contains(&ux) || !(0.0..540.0).contains(&uy) {
                continue;
            }
            let src_x = (ux + 40.0) / 80.0 * src_w as f32;
            let src_y = uy / 540.0 * src_h as f32;
            let px = (src_x as u32).min(src_w - 1);
            let py = (src_y as u32).min(src_h - 1);
            let mut pixel = source.get_pixel(px, py).0;
            pixel.swap(0, 2); // RenderImage 為 BGRA
            canvas.put_pixel(x, y, image::Rgba(pixel));
        }
    }
    let frame = image::Frame::new(canvas);
    let image = Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(frame, 1)));
    if let Ok(mut cache) = CACHE.lock() {
        cache
            .get_or_insert_with(HashMap::new)
            .insert(key, image.clone());
    }
    Some(image)
}

/// 雨刷角度（原版 MoveAnim：8s 開始、170→-170 0.8s、AutoReverse 共 1.6s）。
/// 回傳 None 表示不在刷動期間（本體隱藏，Opacity=0）。
fn wiper_angle(elapsed_secs: f32) -> Option<f32> {
    let t = elapsed_secs - 8.0;
    if !(0.0..=1.601).contains(&t) {
        return None;
    }
    let phase = if t <= 0.8 {
        t / 0.8
    } else {
        ((1.6 - t) / 0.8).clamp(0.0, 1.0)
    };
    Some(170.0 - 340.0 * phase)
}

fn rain_wiper(elapsed_secs: f32, scales: OverlayScales) -> Option<AnyElement> {
    let angle = wiper_angle(elapsed_secs)?;
    let image = rotated_wiper_image(angle)?;
    // 樞紐在設計座標視窗中心 (250, -5)：RainWiper 控制項
    // Canvas.Left=100、寬 300，Wiper 圖 40 寬置中，樞紐
    // x = 100+130+20 = 250；host y=15、Translate Y=-20，樞紐 y=-5。
    // 樞紐位置以 pos_scale 換算（恆在實際視窗中心），540 方圖
    // 尺寸以 size_scale（Widget Size）放大，中心對齊樞紐，
    // 避免非等比拉伸或樞紐偏移。
    let (pivot_x, pivot_y, side, left, top) = wiper_geometry(scales);
    let _ = (pivot_x, pivot_y);
    Some(
        div()
            .absolute()
            .left(gpui::px(left))
            .top(gpui::px(top))
            .child(img(image).w(gpui::px(side)).h(gpui::px(side)))
            .into_any_element(),
    )
}

/// 天氣動畫元素放大倍率（使用者要求再加大 20–30%）：雲、雨滴、
/// 雪花、閃電、霧等元素尺寸 ×1.25。雨刷本體只放大 12.5%
/// （見 WIPER_ELEMENT_SCALE），避免刷臂長度誇張超出視窗。
const FX_ELEMENT_SCALE: f32 = 1.25;
const WIPER_ELEMENT_SCALE: f32 = 1.125;
/// overlay 整體以畫面（視窗）中心為基準縮放（歷程：放大
/// 125% 修雲朵過小/截斷/稀疏 -> 縮小為該版 90%（1.125）->
/// 2026-12-19 使用者要求再縮小為當時的 80%，故 1.125*0.8
/// =0.9；元素總倍率 1.25*0.9=1.125）：元素尺寸與分佈位置
/// 都以視窗中心為原點等比縮放，跟隨 Widget Size 比例不變。
const FX_CENTER_SCALE: f32 = 0.9;

/// overlay 幾何：設計座標 500x280 換算到實際像素的仿射參數。
/// 實際座標 = 設計座標 * pos + off，其中 pos 已含中心放大
/// FX_CENTER_SCALE，off 使設計中心 (250,140) 恆對齊視窗中心；
/// size 為元素尺寸比例（含 FX_ELEMENT_SCALE 與中心放大）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct OverlayScales {
    pos_x: f32,
    pos_y: f32,
    size: f32,
    off_x: f32,
    off_y: f32,
}

impl OverlayScales {
    fn x(&self, design_x: f32) -> f32 {
        design_x * self.pos_x + self.off_x
    }
    fn y(&self, design_y: f32) -> f32 {
        design_y * self.pos_y + self.off_y
    }
}

fn overlay_scales(widget_scale: f32, width: f32, height: f32) -> OverlayScales {
    let base_x = widget_scale * (width / 500.0);
    let base_y = widget_scale * (height / 280.0);
    let pos_x = base_x * FX_CENTER_SCALE;
    let pos_y = base_y * FX_CENTER_SCALE;
    OverlayScales {
        pos_x,
        pos_y,
        size: base_x * FX_ELEMENT_SCALE * FX_CENTER_SCALE,
        // 設計中心 (250,140) 對齊視窗中心 (250*base_x, 140*base_y)。
        off_x: 250.0 * base_x - 250.0 * pos_x,
        off_y: 140.0 * base_y - 140.0 * pos_y,
    }
}

/// 粒子水平分佈範圍（設計座標），供覆蓋範圍測試。
const PARTICLE_X_RANGE: (f32, f32) = (10.0, 490.0);

/// 雨刷幾何（pivot_x, pivot_y, 方圖邊長, left, top），皆為實際
/// 像素：樞紐設計座標 (250,-5) 經中心放大換算後 x 恆在視窗
/// 中心；邊長 540 以中心縮放前的比例 * WIPER_ELEMENT_SCALE
/// 再 +12.5%（同步但不跟全幅中心縮放，避免刷臂誇張超出
/// 視窗），並隨整體縮放同步 *0.72（=0.9*0.8，臂長約牌高
/// 1.01 倍），方圖中心對齊樞紐。
fn wiper_geometry(scales: OverlayScales) -> (f32, f32, f32, f32, f32) {
    let pivot_x = scales.x(250.0);
    let pivot_y = scales.y(-5.0);
    let side = 540.0 * (scales.pos_x / FX_CENTER_SCALE) * WIPER_ELEMENT_SCALE * 1.125 * 0.72;
    (
        pivot_x,
        pivot_y,
        side,
        pivot_x - side / 2.0,
        pivot_y - side / 2.0,
    )
}

/// 天氣動畫 overlay（原版 WeatherFxHost：Margin -100,0,-100,0，
/// 即覆蓋整個 500 寬視窗；此處以 content 300 寬為基準左移 100）。
pub fn weather_fx_overlay(anim: &AnimState, settings: &ClockSettings, scale: f32) -> AnyElement {
    weather_fx_overlay_in(anim, settings, scale, -100.0, -15.0, 500.0, 280.0)
}

/// 天氣動畫 overlay 套用到任意視窗幾何（Sense4/Modern/Wide 共用）：
/// 粒子座標以 500x280 設計座標定義並覆蓋全幅（雨刷樞紐在
/// x=250 中心），位置與尺寸同一套比例換算（見 overlay_scales），
/// 20%–200% 全範圍等比覆蓋整個視窗。
/// `left/top/width/height` 為未乘 Widget Size scale 的設計座標。
#[allow(clippy::too_many_arguments)]
pub fn weather_fx_overlay_in(
    anim: &AnimState,
    settings: &ClockSettings,
    scale: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> AnyElement {
    let px = move |v: f32| gpui::px(v * scale);
    let scales = overlay_scales(scale, width, height);
    let elapsed = anim.fx_elapsed_secs().unwrap_or(999.0);
    let mut overlay = div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(width))
        .h(px(height))
        .overflow_hidden();
    let Some(state) = anim.effective_state(settings) else {
        return overlay.into_any_element();
    };
    match state {
        WeatherState::Clouds | WeatherState::PartlyCloud | WeatherState::PartlySunny => {
            for i in 0..9 {
                overlay = overlay.child(cloud_particle(i, elapsed, false, scales));
            }
        }
        WeatherState::SmallRain | WeatherState::HeavyRain | WeatherState::Storm => {
            let count = match state {
                WeatherState::SmallRain => {
                    if anim.demo == Some(DemoWeather::Rain) {
                        45
                    } else {
                        38
                    }
                }
                WeatherState::HeavyRain => 75,
                _ => 60,
            };
            for i in 0..count {
                overlay = overlay.child(raindrop_particle(i, elapsed, scales));
            }
            for i in 0..11 {
                overlay = overlay.child(layer_drop_particle(i, elapsed, scales));
            }
            overlay = overlay
                .child(rain_cloud(0, elapsed, scales))
                .child(rain_cloud(1, elapsed, scales))
                .child(rain_cloud(2, elapsed, scales))
                .child(rain_streaks(elapsed, scales));
            // 雨刷本體在最上層刷過（原版 RainWiper 在 WeatherFxHost 內，
            // 8s 後刷動；原版僅視窗 Top<=10 時加入，此處一律加入以免
            // 只見痕跡不見本體，差異記於 PARITY.md）。
            if let Some(elapsed) = anim.fx_elapsed_secs() {
                if let Some(wiper) = rain_wiper(elapsed, scales) {
                    overlay = overlay.child(wiper);
                }
            }
            if state == WeatherState::Storm {
                overlay = overlay
                    .child(lightning_flash(elapsed, scales))
                    .child(lightning_bolt(0, elapsed, scales))
                    .child(lightning_bolt(1, elapsed, scales));
            }
        }
        WeatherState::Snow => {
            for i in 0..45 {
                overlay = overlay.child(snowflake_particle(i, elapsed, scales));
            }
        }
        WeatherState::Fog => {
            // 原版 FlipClock 無霧動畫；以低透明度雲 + 白霧脈動近似。
            for i in 0..9 {
                overlay = overlay.child(cloud_particle(i, elapsed, false, scales));
            }
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(width))
                    .h(px(height))
                    .rounded(px(12.0))
                    .bg(rgb(0xffffff))
                    .opacity(0.12 + 0.08 * (elapsed / 6.0 * std::f32::consts::TAU).sin()),
            );
        }
        WeatherState::Wind => {
            for i in 0..9 {
                overlay = overlay.child(cloud_particle(i, elapsed, true, scales));
            }
        }
        WeatherState::Clear | WeatherState::None => {}
    }
    overlay.into_any_element()
}

// ---------- 預報展開/收合、Refresh 進度條、滑鼠透明度 ----------

/// 預報列高度/透明度動畫（原版 Show/HideForecastAnim 0.3s）。
/// 視窗本身的 resize 由呼叫端處理（展開立即、收合延遲 0.3s）。
pub fn forecast_container(
    anim: &AnimState,
    show_forecast: bool,
    row: impl IntoElement,
    scale: f32,
) -> AnyElement {
    let px = move |v: f32| gpui::px(v * scale);
    let generation = anim.forecast_generation;
    if generation == 0 {
        // 初始狀態不播動畫（原版 Loaded 時直接設定 Height/Opacity）。
        return div()
            .w(px(300.0))
            .h(px(if show_forecast { 76.0 } else { 0.0 }))
            .overflow_hidden()
            .opacity(if show_forecast { 1.0 } else { 0.0 })
            .child(row)
            .into_any_element();
    }
    div()
        .w(px(300.0))
        .overflow_hidden()
        .child(row)
        .with_animation(
            SharedString::from(format!("forecast-{generation}")),
            Animation::new(Duration::from_millis(300)),
            move |el, delta| {
                let eased = wpf_ease(delta, 0.3, 0.3);
                let p = if show_forecast { eased } else { 1.0 - eased };
                el.h(px(76.0 * p)).opacity(p)
            },
        )
        .into_any_element()
}

/// 預報列天氣圖示依序淡入：欄位 index 決定延遲
/// （每欄 +90ms），單一圖示淡入 350ms、ease-out。
/// 動畫 id 含 index + sky_code：首次顯示與圖示變更
/// （sky_code 改變）時重新觸發，相同圖示的天氣刷新
/// 不重播；收合後再展開元素重新掛載會再播一次，
/// 符合「首次顯示」語意。GPUI Animation 無 delay，
/// 以總時長 = 延遲 + 淡入、animator 內映射進度實現。
pub fn forecast_icon_fade<E>(element: E, index: usize, sky_code: i32) -> AnyElement
where
    E: IntoElement + gpui::Styled + 'static,
{
    const FADE_MS: f32 = 350.0;
    const STAGGER_MS: f32 = 90.0;
    let delay = index as f32 * STAGGER_MS;
    let total = delay + FADE_MS;
    element
        .with_animation(
            SharedString::from(format!("forecast-icon-{index}-{sky_code}")),
            Animation::new(Duration::from_millis(total as u64)),
            move |el, delta| {
                let p = ((delta * total - delay) / FADE_MS).clamp(0.0, 1.0);
                // ease-out cubic
                let eased = 1.0 - (1.0 - p).powi(3);
                el.opacity(eased)
            },
        )
        .into_any_element()
}

/// Refresh 進度條（原版 WeatherRefreshProgressBar：Height 30、底部、
/// IsIndeterminate、水平漸層 OpacityMask 中央最亮）。
pub fn refresh_progress_bar(scale: f32) -> AnyElement {
    let px = move |v: f32| gpui::px(v * scale);
    div()
        .absolute()
        .left(px(0.0))
        .bottom(px(0.0))
        .w(px(300.0))
        .h(px(30.0))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(12.0))
                .w(px(100.0))
                .h(px(6.0))
                .rounded(px(3.0))
                .bg(rgba(0xffffff99))
                .with_animation(
                    "weather-refresh-progress",
                    Animation::new(Duration::from_millis(1400)).repeat(),
                    move |el, delta| {
                        let left = -100.0 + 400.0 * delta;
                        let center_fade =
                            1.0 - ((left + 50.0 - 150.0) / 150.0).abs().clamp(0.0, 1.0);
                        el.left(px(left)).opacity(0.2 + 0.8 * center_fade)
                    },
                ),
        )
        .into_any_element()
}

/// 滑鼠進入/離開透明度動畫（原版 MouseEnter→1、MouseLeave→Settings.Opacity，
/// 各 0.3s）。包住整個 content。
pub fn hover_opacity_container(
    anim: &AnimState,
    settings: &ClockSettings,
    content: impl IntoElement,
) -> AnyElement {
    let base = settings.common.opacity.clamp(0.0, 1.0) as f32;
    if anim.hover_generation == 0 {
        return div().opacity(base).child(content).into_any_element();
    }
    let (from, to) = if anim.hovered {
        (base, 1.0)
    } else {
        (1.0, base)
    };
    div()
        .child(content)
        .with_animation(
            SharedString::from(format!("hover-opacity-{}", anim.hover_generation)),
            Animation::new(Duration::from_millis(300)),
            move |el, delta| el.opacity(from + (to - from) * delta),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    #[allow(clippy::assertions_on_constants)]
    fn divider_spans_visible_card() {
        // 可見牌面約 9.2..121.2（flip_bg alpha>128 換算）；
        // 轉軸 9.5..121.5 橫貫之，寬 112 為原版 Divider Width，
        // 不得退回只給寬度時的 intrinsic 寬 85.5。
        assert!(DIVIDER_LEFT <= 9.5);
        assert!(DIVIDER_LEFT + DIVIDER_W >= 121.0);
        assert_eq!(DIVIDER_W, 112.0);
        assert!(DIVIDER_H >= 1.0);
    }

    #[test]
    fn sky_code_mapping_matches_original() {
        assert_eq!(weather_state_for_sky_code(2), WeatherState::PartlySunny);
        assert_eq!(weather_state_for_sky_code(8), WeatherState::Clouds);
        assert_eq!(weather_state_for_sky_code(11), WeatherState::Fog);
        assert_eq!(weather_state_for_sky_code(12), WeatherState::SmallRain);
        assert_eq!(weather_state_for_sky_code(18), WeatherState::HeavyRain);
        assert_eq!(weather_state_for_sky_code(15), WeatherState::Storm);
        assert_eq!(weather_state_for_sky_code(22), WeatherState::Snow);
        assert_eq!(weather_state_for_sky_code(32), WeatherState::Wind);
        // 原版 default 為 Clear（與 core 的 None 不同）。
        assert_eq!(weather_state_for_sky_code(1), WeatherState::Clear);
        assert_eq!(weather_state_for_sky_code(999), WeatherState::Clear);
    }

    #[test]
    fn sound_mapping() {
        assert_eq!(
            weather_sound_asset(WeatherState::Storm),
            Some("sounds/sound_thunder.wav")
        );
        assert_eq!(
            weather_sound_asset(WeatherState::Snow),
            Some("sounds/sound_snow.wav")
        );
        assert_eq!(weather_sound_asset(WeatherState::None), None);
    }

    #[test]
    fn date_format_dotnet_subset() {
        // 2026-12-17 為星期四。
        let now = Local.with_ymd_and_hms(2026, 12, 17, 13, 5, 9).unwrap();
        assert_eq!(format_date(now, "ddd, d MMMM", "zh-TW"), "週四, 17 十二月");
        assert_eq!(format_date(now, "ddd, d MMMM", "en-US"), "Thu, 17 December");
        assert_eq!(
            format_date(now, "yyyy/MM/dd HH:mm:ss", "zh-TW"),
            "2026/12/17 13:05:09"
        );
        assert_eq!(format_date(now, "h:mm tt", "zh-TW"), "1:05 下午");
        assert_eq!(format_date(now, "'日期:' d", "zh-TW"), "日期: 17");
    }

    #[test]
    fn unit_conversions() {
        assert_eq!(
            convert_temperature(0.0, TemperatureScale::Celsius, TemperatureScale::Fahrenheit),
            32.0
        );
        assert_eq!(
            convert_temperature(
                212.0,
                TemperatureScale::Fahrenheit,
                TemperatureScale::Celsius
            ),
            100.0
        );
        let kmh = convert_wind_speed(10.0, WindSpeedScale::Ms, WindSpeedScale::Kmh);
        assert!((kmh - 36.0).abs() < 0.001);
        let mph = convert_wind_speed(100.0, WindSpeedScale::Kmh, WindSpeedScale::Mph);
        assert!((mph - 62.137).abs() < 0.01);
    }

    #[test]
    fn levels_match_original_thresholds() {
        assert_eq!(wind_level(19, WindSpeedScale::Kmh), 1);
        assert_eq!(wind_level(20, WindSpeedScale::Kmh), 2);
        assert_eq!(wind_level(50, WindSpeedScale::Kmh), 3);
        assert_eq!(wind_level(88, WindSpeedScale::Kmh), 4);
        // 10 m/s = 36 km/h → lvl2。
        assert_eq!(wind_level(10, WindSpeedScale::Ms), 2);
        assert_eq!(humidity_level(24), 1);
        assert_eq!(humidity_level(25), 2);
        assert_eq!(humidity_level(50), 3);
        assert_eq!(humidity_level(75), 4);
    }

    #[test]
    fn display_hour_12_24() {
        assert_eq!(display_hour(0, 0), (12, Some(false)));
        assert_eq!(display_hour(12, 0), (12, Some(true)));
        assert_eq!(display_hour(13, 0), (1, Some(true)));
        assert_eq!(display_hour(13, 1), (13, None));
    }

    #[test]
    fn overlay_scales_follow_widget_size() {
        // Sense4 400x292、Widget Size 130%：中心縮放前位置比例
        // 1.3*400/500=1.04，overlay 以視窗中心縮放 90%
        // （前版 112.5% 的 80%，2026-12-19 使用者要求）後
        // pos_x=0.936、元素尺寸 1.04*1.25*0.9=1.17；設計中心
        // (250,140) 恆對齊視窗中心 (260, 189.8)。
        let s = overlay_scales(1.3, 400.0, 292.0);
        assert!((s.pos_x - 0.936).abs() < 1e-6);
        assert!((s.size - 1.17).abs() < 1e-6);
        assert!((FX_CENTER_SCALE - 0.9).abs() < 1e-6);
        assert!((s.x(250.0) - 400.0 * 1.3 / 2.0).abs() < 1e-4);
        assert!((s.y(140.0) - 292.0 * 1.3 / 2.0).abs() < 1e-4);
        // 粒子分佈經中心縮小 80% 後落在視窗內（雲 sprite
        // 本身寬，邊緣仍可達視窗邊並羽化淡出，不硬切）。
        assert!(s.x(PARTICLE_X_RANGE.0) > 0.0);
        assert!(s.x(PARTICLE_X_RANGE.1) < 400.0 * 1.3);
        let (pivot_x, _, side, left, _) = wiper_geometry(s);
        assert!((pivot_x - 400.0 * 1.3 / 2.0).abs() < 1e-4);
        // 雨刷臂長約牌高（194*1.3）的 1.01 倍（前版 1.27
        // 倍的 80%，與整體同步縮小）。
        assert!((side / 2.0 / (194.0 * 1.3) - 1.014).abs() < 0.02);
        assert!((left - (pivot_x - side / 2.0)).abs() < 1e-4);
        // 20% / 100% / 200%：中心對齊與放大比例不變（跟隨
        // Widget Size 等比），樞紐恆在視窗中心。
        for widget in [0.2, 1.0, 2.0] {
            let s = overlay_scales(widget, 400.0, 292.0);
            assert!((s.x(250.0) - 400.0 * widget / 2.0).abs() < 1e-4);
            assert!((s.y(140.0) - 292.0 * widget / 2.0).abs() < 1e-4);
            assert!((s.size / (widget * 400.0 / 500.0) - 1.125).abs() < 1e-6);
            let (pivot_x, _, _, _, _) = wiper_geometry(s);
            assert!((pivot_x - 400.0 * widget / 2.0).abs() < 1e-4);
        }
        // FlipClock/Modern/Wide 500 寬：pos = Widget Size * 0.9，
        // 元素尺寸 = Widget Size * 1.125，中心對齊。
        let s = overlay_scales(1.3, 500.0, 280.0);
        assert!((s.pos_x - 1.17).abs() < 1e-6 && (s.size - 1.4625).abs() < 1e-6);
        assert!((s.x(250.0) - 325.0).abs() < 1e-4);
    }

    #[test]
    fn sense4_digit_geometry_matches_preview() {
        // 預覽圖量測：牌 185x194、08 墨跡合寬 165（89.2% 牌寬）、
        // 高 115（59.3% 牌高）、格 pitch 88（47.6% 牌寬）。
        // 換算資訊列寬 376（係數 0.949）：可見牌寬 175.7、
        // 墨跡合寬 156.7、高 109.2。
        // flip_bg 可見牌面實測 alpha>128 為 171x188/197x216，
        // 設計座標（129x142）112.0x123.6；design_scale=1.569
        // 得可見牌 175.7x194.0。前版誤估 120.3 寬、ds=1.46，
        // 可見牌僅 163.5，墨跡佔 95.7%（使用者回報數字過大）。
        let design_scale = 1.569f32;
        let card_w = 171.0 / 197.0 * 129.0 * design_scale;
        assert!((card_w - 175.7).abs() < 0.5, "card_w {card_w}");
        let geom = TabGeometry::new(true);
        let pitch = geom.digit_w * design_scale;
        // 數字圖 146x200，0 墨跡 x6..139、8 墨跡 x9..136。
        let ink_w = pitch + (136.0 / 146.0) * pitch - (6.0 / 146.0) * pitch;
        assert!((ink_w - 156.7).abs() < 1.0, "ink_w {ink_w}");
        assert!((ink_w / card_w - 0.892).abs() < 0.01);
        // 左右邊距各約 5.4% 牌寬（pair 置中於可見牌面）。
        let margin = (card_w - ink_w) / 2.0;
        assert!((margin / card_w - 0.054).abs() < 0.01);
        let ink_h = geom.digit_h * design_scale * (190.0 / 200.0);
        assert!((ink_h - 109.2).abs() < 1.0, "ink_h {ink_h}");
        // 上/下 Clip 合計涵蓋整張數字圖，翻頁不裁切。
        assert!((geom.top_clip_h + geom.bottom_clip_h - geom.digit_h).abs() < 0.01);
    }

    #[test]
    fn initial_flip_sequence() {
        let now = Instant::now();
        // 22:19（24 小時制）：小時 21→22 一頁，分鐘 17→18→19 兩頁。
        let (hour, minute) = initial_flip_tabs(1, 22, 19, now);
        assert_eq!(hour.sequence(), vec![(21, 22)]);
        assert_eq!(minute.sequence(), vec![(17, 18), (18, 19)]);
        // 00:00：小時 23→0，分鐘 58→59→0。
        let (hour, minute) = initial_flip_tabs(1, 0, 0, now);
        assert_eq!(hour.sequence(), vec![(23, 0)]);
        assert_eq!(minute.sequence(), vec![(58, 59), (59, 0)]);
        // 00:01：分鐘 59→0→1。
        let (_, minute) = initial_flip_tabs(1, 0, 1, now);
        assert_eq!(minute.sequence(), vec![(59, 0), (0, 1)]);
        // 12 小時制：00 時顯示 12，前值 11；12 時前值亦 11。
        let (hour, _) = initial_flip_tabs(0, 0, 30, now);
        assert_eq!(hour.sequence(), vec![(11, 12)]);
        let (hour, _) = initial_flip_tabs(0, 12, 30, now);
        assert_eq!(hour.sequence(), vec![(11, 12)]);
        let (hour, _) = initial_flip_tabs(0, 13, 30, now);
        assert_eq!(hour.sequence(), vec![(12, 1)]);
    }

    #[test]
    fn minute_update_flips_minute_only_and_hour_update_flips_both() {
        let now = Instant::now();
        let (mut hour, mut minute) = initial_flip_tabs(1, 22, 19, now);
        let later = now + Duration::from_secs(10);
        hour.advance(later);
        minute.advance(later);
        assert_eq!(hour.settled_value(), 22);
        assert_eq!(minute.settled_value(), 19);
        // 分鐘更新 19→20：只翻分鐘一頁。
        hour.observe_at(22, later);
        minute.observe_at(20, later);
        assert!(hour.sequence().is_empty());
        assert_eq!(minute.sequence(), vec![(19, 20)]);
        // 整點 22:59→23:00：時與分各翻一頁。
        let (mut hour, mut minute) = initial_flip_tabs(1, 22, 59, now);
        hour.advance(later);
        minute.advance(later);
        hour.observe_at(23, later);
        minute.observe_at(0, later);
        assert_eq!(hour.sequence(), vec![(22, 23)]);
        assert_eq!(minute.sequence(), vec![(59, 0)]);
        // 跨日 23:59→00:00。
        let (mut hour, mut minute) = initial_flip_tabs(1, 23, 59, now);
        hour.advance(later);
        minute.advance(later);
        hour.observe_at(0, later);
        minute.observe_at(0, later);
        assert_eq!(hour.sequence(), vec![(23, 0)]);
        assert_eq!(minute.sequence(), vec![(59, 0)]);
    }

    #[test]
    fn observe_same_value_never_reflips() {
        // Demo/Refresh/天氣更新期間反覆 observe 目前值不得造成跳動；
        // 初始翻頁進行中 observe 目前值也不得排入額外頁。
        let now = Instant::now();
        let (mut hour, mut minute) = initial_flip_tabs(1, 22, 19, now);
        for i in 0..20 {
            let t = now + Duration::from_millis(i * 100);
            hour.observe_at(22, t);
            minute.observe_at(19, t);
        }
        let later = now + Duration::from_secs(10);
        hour.advance(later);
        minute.advance(later);
        assert_eq!(hour.settled_value(), 22);
        assert_eq!(minute.settled_value(), 19);
        assert!(hour.sequence().is_empty());
        assert!(minute.sequence().is_empty());
        assert!(!hour.is_flipping(later));
        assert!(!minute.is_flipping(later));
    }

    #[test]
    fn flip_angle_gravity_bounce_and_duration() {
        let pi = std::f32::consts::PI;
        // 單頁總時長（落下+安定）在影片目標 0.22-0.3s 附近，
        // 分鐘 Speed 0.85 更緊湊。
        let total = FLIP_FALL_SECS + FLIP_SETTLE_SECS;
        assert!((0.30..=0.34).contains(&total), "total {total}");
        assert!((0.22..=0.30).contains(&(FLIP_FALL_SECS * 0.85 + FLIP_SETTLE_SECS * 0.85)));
        // Delay 段角度 0，落下結束恰 pi。
        assert_eq!(flip_angle(0.0), 0.0);
        assert_eq!(flip_angle(-1.0), 0.0);
        assert!((flip_angle(FLIP_FALL_SECS) - pi).abs() < 1e-6);
        // 重力 ease-in：角速度單調加速（等距取樣差分遞增）。
        let samples: Vec<f32> = (0..=10)
            .map(|i| flip_angle(FLIP_FALL_SECS * i as f32 / 10.0))
            .collect();
        for w in samples.windows(3) {
            assert!(w[2] - w[1] > w[1] - w[0], "not accelerating: {samples:?}");
        }
        // 前半程角度小於線性（起步慢、後段快落）。
        assert!(flip_angle(FLIP_FALL_SECS / 2.0) < pi / 2.0);
        // 落地彈跳：安定段角度短暫小於 pi（回彈），幅度小且收斂。
        let bounce_min = (0..=20)
            .map(|i| flip_angle(FLIP_FALL_SECS + FLIP_SETTLE_SECS * i as f32 / 20.0))
            .fold(f32::MAX, f32::min);
        assert!(bounce_min < pi - 0.01, "no bounce {bounce_min}");
        assert!(bounce_min > pi - FLIP_BOUNCE_RAD - 0.01);
        assert_eq!(flip_angle(FLIP_FALL_SECS + FLIP_SETTLE_SECS), pi);
        assert_eq!(flip_angle(10.0), pi);
    }

    #[test]
    fn flip_perspective_free_edge_wider_than_hinge() {
        let pi = std::f32::consts::PI;
        // 靜止（theta=0/pi）無放大；翻到水平時自由邊放大最多，
        // 鉸鏈邊恆為 1，梯形自由邊寬於鉸鏈邊。
        assert_eq!(flip_perspective_scale(40.0, 0.0), 1.0);
        assert!((flip_perspective_scale(40.0, pi) - 1.0).abs() < 1e-6);
        assert_eq!(flip_perspective_scale(0.0, pi / 2.0), 1.0);
        let free = flip_perspective_scale(40.0, pi / 2.0);
        assert!(free > 1.10 && free < 1.16, "free {free}");
        assert!(flip_perspective_scale(40.0, pi / 3.0) > flip_perspective_scale(20.0, pi / 3.0));
        // 投影 y：上半為負、下半為正、水平時貼鉸鏈。
        assert!(flip_project_y(40.0, 0.0) < -39.9);
        assert!(flip_project_y(40.0, pi) > 39.9);
        assert!(flip_project_y(40.0, pi / 2.0).abs() < 1e-4);
    }

    #[test]
    fn flip_strips_continuous_and_overlapping() {
        // 破圖修正：來源列連續覆蓋葉片、相鄰 strip 投影重疊或
        // 恰接（無縫露出靜態舊數字），靜止角度與版面對齊。
        let pi = std::f32::consts::PI;
        for leaf_h in [33.9_f32, 39.3, 54.0] {
            for theta in [
                0.0,
                pi / 6.0,
                pi / 3.0,
                pi / 2.0,
                2.0 * pi / 3.0,
                pi - 0.05,
                pi,
            ] {
                let strips = flip_strip_geometry(leaf_h, theta, 0.75);
                assert_eq!(strips.len(), FLIP_STRIPS);
                assert_eq!(strips[0].s0, 0.0);
                assert!((strips[FLIP_STRIPS - 1].s1 - leaf_h).abs() < 1e-4);
                for pair in strips.windows(2) {
                    // 來源連續：下一條 s0 等於本條名義終點，
                    // 本條延伸列覆蓋下一條起始列（重疊）。
                    assert!((pair[1].s0 - pair[0].base_s1).abs() < 1e-4);
                    assert!(pair[0].s1 >= pair[1].s0 - 1e-4);
                }
                // 投影區間聯集無間隙（依 y_top 排序檢查）。
                let mut intervals: Vec<(f32, f32)> = strips
                    .iter()
                    .map(|g| (g.y_top, g.y_top + g.height))
                    .collect();
                intervals.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                let mut covered_to = intervals[0].1;
                for (top, bottom) in &intervals[1..] {
                    assert!(
                        *top <= covered_to + 1e-3,
                        "gap at theta {theta}: top {top} > covered {covered_to}"
                    );
                    covered_to = covered_to.max(*bottom);
                }
                // 明暗遮罩落在 strip 內。
                for g in &strips {
                    assert!(g.shade_top >= -1e-4);
                    assert!(g.shade_top + g.base_height <= g.height + 1e-3);
                }
            }
            // theta=0 葉片貼上半（-leaf_h..0）、theta=pi 貼下半
            // （0..leaf_h），與靜態版面對齊。
            let top = flip_strip_geometry(leaf_h, 0.0, 0.75);
            let min_y = top.iter().map(|g| g.y_top).fold(f32::MAX, f32::min);
            let max_y = top
                .iter()
                .map(|g| g.y_top + g.height)
                .fold(f32::MIN, f32::max);
            assert!((min_y + leaf_h).abs() < 1e-3, "min_y {min_y}");
            assert!(max_y.abs() < 1e-3, "max_y {max_y}");
            let bottom = flip_strip_geometry(leaf_h, pi, 0.75);
            let min_y = bottom.iter().map(|g| g.y_top).fold(f32::MAX, f32::min);
            let max_y = bottom
                .iter()
                .map(|g| g.y_top + g.height)
                .fold(f32::MIN, f32::max);
            assert!(min_y.abs() < 1e-3, "min_y {min_y}");
            assert!((max_y - leaf_h).abs() < 1e-3, "max_y {max_y}");
        }
    }

    #[test]
    fn date_format_month_day_weekday_zh() {
        // 使用者要求的新增格式「12月17日, 週四」，月/日不補零。
        let tz = chrono::FixedOffset::east_opt(8 * 3600).unwrap();
        let dec17 = tz.with_ymd_and_hms(2026, 12, 17, 22, 19, 0).unwrap();
        assert_eq!(format_date(dec17, "M月d日, ddd", "zh-TW"), "12月17日, 週四");
        // 2026-01-05 為星期一。
        let jan5 = tz.with_ymd_and_hms(2026, 1, 5, 9, 0, 0).unwrap();
        assert_eq!(format_date(jan5, "M月d日, ddd", "zh-TW"), "1月5日, 週一");
    }

    #[test]
    fn wiper_angle_sweeps_once() {
        assert_eq!(wiper_angle(7.9), None);
        assert_eq!(wiper_angle(8.0), Some(170.0));
        assert!(wiper_angle(8.4).unwrap().abs() < 0.01);
        assert!((wiper_angle(8.8).unwrap() + 170.0).abs() < 0.01);
        assert_eq!(wiper_angle(9.6), Some(170.0));
        assert_eq!(wiper_angle(9.7), None);
    }

    #[test]
    fn fx_plays_once_then_stops() {
        assert_eq!(
            fx_duration(WeatherState::SmallRain),
            Duration::from_secs(36)
        );
        assert_eq!(fx_duration(WeatherState::Clouds), Duration::from_secs(12));
        assert_eq!(fx_duration(WeatherState::Clear), Duration::ZERO);
    }

    #[test]
    fn demo_parse() {
        assert_eq!(DemoWeather::parse("clouds"), Some(DemoWeather::Clouds));
        assert_eq!(DemoWeather::parse("Snow"), Some(DemoWeather::Snow));
        assert_eq!(DemoWeather::parse("bogus"), None);
    }
}
