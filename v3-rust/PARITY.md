# HTC Home v3 → Rust + GPUI 重寫：Parity 驗收清單

原版：`../v3`（HTC Home 3.x，.NET Framework 4.8 WPF，4 個獨立 widget exe +
Home.Base / Weather.Base / UIFramework.Weather / Home.Packaging / Package /
Extensions/Weather/{MSN,OpenMeteo,Wttr} / WeatherFX；436 檔、129 個 .cs、59 個 .xaml）。

本文件逐項對照原碼盤點，是「功能與介面一模一樣」的驗收清單。
狀態：**完成**（已實作並驗證）／**進行中**（部份實作）／**待驗證**（已實作、待使用者目視或實機確認）／**未開始**。

> 第一階段（2026-12-17）：workspace 骨架 + Clock FlipClock 垂直切片 + 雙架構打包。
> 第二階段（2026-12-17）：Clock 補齊——8 種樣式、Options、右鍵選單、動畫/音效、
> MSN/Wttr 供應商、共通行為（置頂/Pin/透明度/縮放/位置/開機啟動/menu bar）。
> 介面視覺對齊待使用者目視確認；Weather/News/Photos 仍為骨架，不得宣稱已與原版一致。

## 共用基礎（Home.Base / Weather.Base → `htchome-core` / `htchome-ui`）

| 原版項目 | Rust 對應 | 狀態 | 備註 |
|---|---|---|---|
| `Weather.Base/WeatherData.cs`、`ForecastData.cs`、`LocationData.cs` | `htchome-core::weather` | 完成 | 欄位對齊；原版拼字 `Curent` 正名 `current` |
| `TemperatureScale` / `WindSpeedScale` / `WeatherState` enum | `htchome-core::weather` | 完成 | |
| `WeatherConverter.ConvertSkyCodeToWeatherState` | `sky_code_to_state()` | 進行中 | core 分類與原版不同；Clock 動畫內以 `weather_state_for_sky_code` 逐項對齊原版，待回移 core |
| `SunCalculator.cs`（日出日落） | NOAA 太陽位置近似（providers 內） | 進行中 | 誤差約 1 分鐘、門檻同 -0.833°；未逐行移植原演算法 |
| `IWeatherProvider` 介面 | `htchome-core::providers::WeatherProvider` | 完成 | |
| `Extensions/Weather/OpenMeteo`（geocoding + forecast + WMO 對照 + caption） | `OpenMeteoProvider` | 完成 | 已實測真實抓取；caption 補 zh-TW（原版僅 en/ru）；搜尋結果批次溫度（`ParseSearchResultsWeather`）未移植 |
| `Extensions/Weather/MSN`（596 行，service.weather.microsoft.com） | `MsnProvider` | 完成／待驗證 | 請求/解析/圖示對照移植，含原版怪癖；真實抓取臺北 19° 多雲、預報 5 天 |
| `Extensions/Weather/Wttr`（wttr.in j1） | `WttrProvider` | 完成／待驗證 | j1 解析/WWO 對照移植；真實抓取臺北 19°、預報 3 天；`lang_zh` 實際回英文為 wttr.in 現況 |
| `XmlSerializable` 設定持久化（XML） | `htchome-core::settings`（JSON，`~/Library/Application Support/HTC Home/`） | 進行中 | 格式與位置為 macOS 慣例，與原版不同；欄位/預設值對齊（見下方差異） |
| `GeneralHelper.Proxy`（系統/自訂 proxy） | 設定欄位保留 | 未開始 | HTTP 層尚未套用 proxy |
| `ExtrasManager` / `ExtrasInfo`（擴充/外掛載入、`.ext.xml`） | Options Extras 分頁 | 進行中 | 掃描 `.ext.xml` 列表、Install 解壓 `.hhpack` 至 Application Support、Delete 二段確認；供應商/動畫擴充動態載入未做（內建三家供應商與動畫） |
| `E.cs`（路徑/環境）、`WinAPI.cs`、`Dwm.cs`（Aero 玻璃）、`Unminimizer.cs` | `platform.rs`（objc2） | 進行中 | 無邊框透明視窗、NSWindow 層級/透明度已接；Aero/軟體渲染/Unminimizer 無 macOS 對應，欄位保留 |
| `Resources/Colors.xaml`、`StyleItemRadioButton.xaml`、`TabControlGlass.xaml`、`WeatherRefreshProgressBar.xaml` | Options 自繪樣式 + Refresh 進度條 | 進行中 | 玻璃分頁樣式近似，未逐像素對齊；進度條以移動光帶近似 indeterminate |
| 更新檢查（`updates.xml`、`Update.exe`、UpdateTimer） | Options 設定可編輯 | 進行中 | 無更新伺服器/Update.exe 未移植，Check now 明說無法檢查 |
| `Home.Packaging`（7z 解壓、ExtractionWindow）、`Package` | `scripts/package-macos.sh` | 進行中 | macOS .app 打包已做；原版安裝/解壓流程不適用 macOS，待重新設計 |
| 多語系（Resources.resx / ru-RU） | 語言設定（天氣 caption/日期名稱） | 進行中 | 介面標籤用原版英文，未完整多語系化 |
| 天氣音效 `Home.Base/Extras/WeatherSounds/*.wav`（9 檔） | `assets/sounds/` 嵌入 + afplay | 完成／待驗證 | 狀態對照同原版；EnableSounds 控制；未實際出聲測試（靜音解碼驗證） |
| 天氣動畫（WeatherAnimation：Cloud/Lightning/RainCloud/RainWiper/Raindrop/Snowflake；WeatherAnimationNew；WeatherFx 粒子） | 進行中／待驗證 | 雨/雪/雲/閃電 GPUI 動畫；只在啟動/天氣更新/Demo 播放一次後消失（不常駐 repeat）；雨刷本體預旋轉圖片 170→-170 AutoReverse，樞紐在視窗中心；粒子確定性 hash，Instant/elapsed 驅動避免 hover 重啟。overlay 幾何：設計座標 500x280 覆蓋整個視窗，位置 pos_x=Widget Size*width/500、pos_y=Widget Size*height/280，粒子分佈 x10..490、雲/雨雲/閃電/痕跡/霧皆全幅，FlipClock/Sense4/Modern/Wide 共用；使用者要求元素再加大 20–30%：元素尺寸 size=pos_x*1.25（雲/雨滴/雪花/閃電/霧），雨刷本體只放大 12.5%（長度約牌高 1.25 倍，避免誇張超出視窗），樞紐恆在視窗中心，20%–200% 跟隨 Widget Size 等比，幾何測試斷言覆蓋/放大比例/雨刷相對長度；使用者再要求整體放大：overlay 以視窗中心為基準再放大 125%（FX_CENTER_SCALE，元素尺寸與分佈位置以中心等比，元素總倍率 1.5625，雨刷同步 +12.5% 臂長約牌高 1.4 倍、樞紐恆中心）；使用者再要求縮小為該版的 90%：FX_CENTER_SCALE 1.25→1.125（仍以視窗中心為基準，元素尺寸與分佈位置同步縮小，元素總倍率 1.40625，雨刷長度同步縮小 10% 臂長約牌高 1.27 倍、樞紐恆中心，雲羽化/密度/單次播放不變），雲 sprite 執行期 alpha 邊緣羽化（左右/上 22%、下 30%）修邊緣硬切截斷，密度提高（雲 5→9 朵相位錯開 opacity 上限 0.85、雨雲加中央第三朵、雨滴 25/50/40→38/75/60、layer_drop 7→11、雪 30→45），單次播放不變 |
| 字型 DroidSans / DroidSansMono | `assets/fonts/` 嵌入並註冊 | 完成 | Apache 2.0，見 assets/NOTICE.md |
| 天氣圖 `UIFramework.Weather/Images/*.png` | `assets/weather/` 嵌入 | 完成 | 97 張 png 嵌入 binary |

## 共通行為（四個 widget 的 App.xaml.cs / 主視窗）

| 行為 | 狀態 | 備註 |
|---|---|---|
| 依 Settings.Style 開對應主視窗 | 完成 | Clock 8 種樣式皆可啟動；樣式切換重開主視窗 |
| 視窗拖曳（MouseMove + DragMove，Pin 時不可拖） | 完成／待驗證 | Pin 時不可拖；拖曳結束存位置 |
| 右鍵選單（Refresh / Pin / TopMost / Options / Close 等，逐 widget 見下） | 完成／待驗證 | Clock 原生 NSMenu；Weather/News/Photos 未做 |
| 托盤圖示（UseTrayIcon，Win7 前預設；選單含 Widgets 子選單與 Close） | 進行中 | macOS menu bar status item + Widgets 子選單啟動兄弟 widget；左鍵點擊開選單（原版啟動視窗） |
| 永遠置頂（TopMost） | 完成／待驗證 | NSWindow level 3 |
| Pin（釘選、不可拖） | 完成／待驗證 | 不可拖 + 所有 Space；層級維持 normal(0)，點選可浮到最上層（2026-12-19 修正，見下） |
| 透明度（Opacity）、縮放（Scale）、位置記憶（Left/Top） | 完成／待驗證 | 內容座標同步縮放；透明度下限 0.05；位置超出螢幕置中，放大後 origin 夾回螢幕內。Widget size 範圍原版 20%–100%，應使用者要求上限放大為兩倍 200%（20%–200%，下限/預設不變；範圍定義在 htchome-core 共用層） |
| 開機啟動（Autostart，Windows 登錄） | 完成／待驗證 | LaunchAgent plist（含 -c 參數），下次登入生效 |
| 滑鼠進入/離開透明度動畫（MouseEnter/MouseLeave Storyboard） | 進行中 | FlipClock 0.3s 動畫容器；其他樣式直接切換 alpha |
| 檢查更新（CheckForUpdates / SilentUpdate / UpdateInterval） | 進行中 | 設定可編輯；無更新伺服器，Check now 明說無法檢查 |
| 語言切換（Language） | 進行中 | 天氣 caption/日期名稱即時切換；介面未多語系化 |
| 自訂 config 參數（-c） | 完成 | `-c`/`/c`/`--config`，JSON 內容、原子寫入；天氣快取隨 config 路徑 |

## Clock（`Widgets/Clock` → `htchome-clock`）

### 主視窗樣式（Styles enum 原版 8 種 + 新增 1 種）

| 樣式 | 原版尺寸 | 狀態 | 備註 |
|---|---|---|---|
| FlipClock | 500x200（預報展開 500x292，原版 280） | 進行中／待驗證 | 翻頁狀態機照原版（初始小時翻一頁、分鐘翻兩頁；分鐘更新只翻分鐘、整點時分各翻一頁；Demo/Refresh/天氣更新不重翻，與原碼一致），Instant 驅動 + display link 幀請求（2026-12-19 起，見下），不用 GPUI with_animation（其元素 id 路徑 key 會因 hover 容器 generation 變化重啟動畫，造成舊值反覆整面顯示——2026-12-17 錄影跳動根因）；天氣動畫/音效單次播放；預報展開高度由 280 加至 292（內容總高 289，修正預報溫度列底部被裁切）；待使用者再錄影確認流暢度 |
| ModernFlipClock | 500x300 | 進行中／待驗證 | 版面/預報 5 格對齊 XAML；翻頁共用 FlipClock 狀態機；天氣動畫 overlay 與 FlipClock 共用（單次播放，座標依視窗幾何換算），Demo 可見 |
| WideFlipClock | 500x275 | 進行中／待驗證 | 同上（翻頁狀態機 + 天氣動畫 overlay 共用）；2026-12-18 修正：轉軸 divider 只給寬度時 GPUI 以 intrinsic 邏輯尺寸（171/2=85.5）繪製、只剩中段，改同時給寬高 112x2 + Fill 橫貫可見牌面（所有非 Sense4 翻頁樣式共用，am/pm 同步修正）；主玻璃圖上移 6（top35→29，分界約 98.6→92.6，偏離原版 XAML 的視覺調整）；預報玻璃圖 top 誤置 175（ForecastGrid 高100、圖高72，WPF 置中應為 189）修正為 189，與主面板間距約 20，預報列下移 6 至 186 |
| Sense4FlipClock | 原版 500x200（展開 275）；Rust 版 400x292（展開 370） | 進行中／待驗證 | 依使用者要求以預覽圖（447x319）量測比例為準：牌 bbox 左 26..209、右 237..421（各約 185 寬）、y14..208（194 高）、間距 27、外緣 396；08 墨跡合寬 165=89.2% 牌寬、高 115=59.3% 牌高、左右邊距各 5.4%。換算資訊列寬 376（係數 0.949）：可見牌 175.7、間距 25.6、數字 pitch 82.9、墨跡 156.7x109.2。flip_bg 可見牌面實測 alpha>128 為 171x188/197x216（設計座標 112.0x123.6），design_scale=1.569 得可見牌 175.7x194.0、數字格 82.9、圖高 114.9，墨跡佔牌寬 89.2%（前版誤估可見牌 120.3 寬、ds=1.46，實際可見牌僅 163.5，墨跡佔 95.7%，使用者回報數字過大，已修正）；牌可見外緣 12..388 與資訊列對齊。資訊列同寬黑列 top218、高66，天氣圖示 162（使用者要求 116→130 後再放大約 25%，中心 (200,212)；資產可見邊界月亮 139x147/256、太陽 181x191/256，可見寬月亮約 88、太陽約 115，不遮日期/溫度；FlipClock 110→138、Modern 120→150、Wide 170→212 同步 +25% 保持中心），子元素固定 top/line-height 全部落在列內（前版 flex 累積預設行高使高低溫被擠到列下方裁切，已修正並加幾何測試），高低溫橫式，預報同寬黑列；翻頁共用狀態機；天氣動畫 overlay 覆蓋全視窗；待目視確認 |
| FlipClockNoWeather | 300x156（原版 300x180） | 進行中／待驗證 | 無天氣/日期（原版即無）；翻頁共用狀態機；轉軸修正同 Wide（共用 flip_tab）；玻璃圖 base_default 同步上移 6（top35→29，分界約 82→76）。2026-12-18 使用者截圖：底板下方多空白與預覽圖不同——根因為 image_at 未約束 wrapper 尺寸，Windows 上 img 依資產長寬比（452x272）決定高度，玻璃圖向下溢出底板；image_at 改 wrapper 明確寬高+overflow_hidden 裁切（所有樣式共用），視窗高 180→156 去除底板下方透明空白（刻意偏離原版） |
| Sense4WideFlipClock | 新增樣式（原版無）744x223（預報展開 744x301；2026-12-19 底框加寬 84） | 進行中／待驗證 | 使用者新增：Sense4FlipClock 的寬版，版面關係如 FlipClock→WideFlipClock。上半部依使用者 Sense 寬版參考圖（Budapest 1277x486，牌約 262x290）嚴格換算：牌面維持 Sense4 尺寸（可見牌 23..400、y5..199），底板左露 17（9.7% 牌寬，參考圖 26/262=9.9%），突出黑色面板上緣 39（20.1% 牌高，面板 6..732 x 44..215，高 171），牌底到面板底 16（8.2% 牌高，去除下半部空白），面板取消玻璃效果改黑色漸層（上深下略淺，GPUI linear_gradient）；右側資訊區 x418（分鐘牌右緣間距 18）日期 top63（既有日期格式）/大溫度 46 top96+上標單位/高低溫在大溫度右側偏下 top124（緊湊格式）/地點 22 top154/狀況 17 top182，風速濕度併入狀況行右側（參考圖無此列）；天氣圖示 160 中心 (674,104) 靠右、不遮溫度；2026-12-19 使用者截圖日期「12月19日, 週六」之「六」被圖示遮擋（日期寬約 114、右緣 532，圖示在日期列 alpha 可見左緣最左約 510），底框由 660 加寬 84 至 744（面板/預報列 642→726、圖示中心 590→674、高低溫左 516→600、視窗 756→840），加寬後圖示可見左緣最左約 594，繁中日期間距約 62、英文預設「Wed, 31 December」寬約 163 右緣 581 亦完整，超長格式日期最大寬 176 省略號截斷；幾何測試斷言日期右緣+間距 <= 圖示盒左緣，scale 0.9/1.0/2.0 與預報開合截圖驗證（~/workspace/htchome-shots/sense4wide-wide-*.png）；左下日期移除。五天預報全寬列上移至 219..293（與面板底間距 4）底色同步黑色漸層；翻頁/天氣動畫 overlay/覆寫位置名稱/預報展開收合/Widget Size 共用既有機制；樣式列舉、設定持久化、設定頁選擇（預覽圖為英文介面實拍 sense4wideflipclock_preview.png）、右鍵選單與 menu bar 切換已接入 |
| AnalogClockBig | 300x300 | 進行中／待驗證 | 指針預旋轉、day/night 底、名稱膠囊；無 LoadAnim |
| AnalogClockSmall | 220x220 | 進行中／待驗證 | 同上 |
| DualClock | 422x200 | 進行中／待驗證 | 雙時區（含 Windows 時區 id）、雙名稱恆顯示 |

### FlipClock 細節對照

| 原版項目 | 狀態 | 備註 |
|---|---|---|
| FlipTab 3D 翻頁動畫（Viewport3D、0.7s、Delay/Speed、陰影） | 進行中／待驗證 | 依使用者提供的 HTC Sense 3.0 參考影片（youtube LA3HgzKhFwQ）30fps 逐幀復刻：每頁約 5-7 幀，單頁落下 0.24s（分鐘 Speed 0.85）+ 落地彈跳安定 0.09s（回彈約 4 度衰減正弦），角度重力 ease-in t^1.9，初始 Delay 小時 0.12/分鐘 0.08 節奏緊湊（原版 WPF 0.7s 較慢，以影片為準）；GPUI 無真透視，葉片切 24 條水平 strip 逐條透視投影（焦距 340 設計單位，自由邊放大約 1.13 倍呈梯形；相鄰 strip 投影重疊約 1.5px、來源列連續延伸，明暗只覆蓋非重疊區——前版 14 條恰接，像素取整縫隙露出靜態舊數字形成水平條紋破圖，使用者錄影回報後修正並加 strip 連續/重疊/靜止對齊幾何測試）+ 角度明暗/鉸鏈陰影/下半投影/自由邊高光；上半靜態新值、下半靜態舊值、葉片依角度切換舊上半/新下半；Modern/Wide/Sense4/NoWeather 共用；待使用者錄影對照 |
| 每秒/每分更新時間 | 完成 | 1 秒 timer；顯示時/分 |
| 12/24 小時制（TimeFormat）+ am/pm 圖 | 完成／待驗證 | Options 可切換；個位數左數字隱藏置中照原版 |
| 日期格式（DateFormat "ddd, d MMMM"） | 完成／待驗證 | .NET 格式子集 + zh-TW 星期/月份；Options 原版 7 種 + 使用者要求新增「M月d日, ddd」（顯示如「12月17日, 週四」，月/日不補零，原版沒有此選項；非中文語言星期用英文、月/日字樣保留）共 8 種即時預覽，所有有日期的樣式共用 |
| 天氣：地點/狀況/溫度/高低溫（ShowHighLow） | 完成／待驗證 | 三家供應商真實資料；H:/L: 標籤照原版 |
| 體感溫度（ShowFeelsLike）、風速（ShowWindSpeed+wind_lvl 圖）、濕度（ShowHumidity+humidity_lvl 圖） | 完成／待驗證 | 門檻/tooltip/覆蓋順序照原碼；附加資訊時視窗高 210 |
| 天氣圖示點擊展開/收合預報（0.3s 高度動畫） | 進行中／待驗證 | 展開立即 resize、收合動畫完 resize（原版視窗高度同步動畫） |
| 預報列 4 格（Order 1,3,0,2、第一格「明天」、tooltip、點開 Url） | 完成／待驗證 | 資料取 ForecastList[1..=4]（Order 僅動畫延遲，舊切片誤用已修正）；tooltip/點擊開連結已做 |
| 天氣更新間隔（RefreshInterval，預設 20 分）+ Refresh 進度條 | 完成／待驗證 | 定時更新 + 抓取進度條近似 |
| 未設定地點時 SetupLocation 提示 | 完成／待驗證 | 清除 location_code 後顯示；預設仍臺北（差異見下） |
| 天氣動畫（WeatherAnimation：Cloud/Lightning/RainCloud/RainWiper/Raindrop/Snowflake；WeatherAnimationNew；WeatherFx 粒子） | 進行中／待驗證 | 雨/雪/雲/閃電 GPUI 動畫；只在啟動/天氣更新/Demo 播放一次後消失（不常駐 repeat）；雨刷本體預旋轉圖片 170→-170 AutoReverse，樞紐在視窗中心；粒子確定性 hash，Instant/elapsed 驅動避免 hover 重啟。overlay 幾何：設計座標 500x280 覆蓋整個視窗，位置 pos_x=Widget Size*width/500、pos_y=Widget Size*height/280，粒子分佈 x10..490、雲/雨雲/閃電/痕跡/霧皆全幅，FlipClock/Sense4/Modern/Wide 共用；使用者要求元素再加大 20–30%：元素尺寸 size=pos_x*1.25（雲/雨滴/雪花/閃電/霧），雨刷本體只放大 12.5%（長度約牌高 1.25 倍，避免誇張超出視窗），樞紐恆在視窗中心，20%–200% 跟隨 Widget Size 等比，幾何測試斷言覆蓋/放大比例/雨刷相對長度；使用者再要求整體放大：overlay 以視窗中心為基準再放大 125%（FX_CENTER_SCALE，元素尺寸與分佈位置以中心等比，元素總倍率 1.5625，雨刷同步 +12.5% 臂長約牌高 1.4 倍、樞紐恆中心）；使用者再要求縮小為該版的 90%：FX_CENTER_SCALE 1.25→1.125（仍以視窗中心為基準，元素尺寸與分佈位置同步縮小，元素總倍率 1.40625，雨刷長度同步縮小 10% 臂長約牌高 1.27 倍、樞紐恆中心，雲羽化/密度/單次播放不變），雲 sprite 執行期 alpha 邊緣羽化（左右/上 22%、下 30%）修邊緣硬切截斷，密度提高（雲 5→9 朵相位錯開 opacity 上限 0.85、雨雲加中央第三朵、雨滴 25/50/40→38/75/60、layer_drop 7→11、雪 30→45），單次播放不變 |
| 天氣音效（EnableSounds） | 完成／待驗證 | afplay 播放嵌入 wav；未實際出聲測試 |
| 右鍵選單：Demo（Clouds/Lightning/Snow/Rain）、Refresh、ShowForecast（勾選）、Pin、TopMost、Options、Close | 完成／待驗證 | 原生 NSMenu，全部生效；Demo 只播動畫不播音效照原版 |
| 關閉時儲存天氣快取（Clock.Weather.data）/ LastHour 等 | 完成 | JSON 快取，啟動載入、更新後與關閉時儲存；FlipClock 與其他 7 種樣式（StyledClockView）皆啟動載入快取立即顯示再背景更新（前版 StyledClockView 未載入快取，重啟閃「載入中…」+太陽圖示+溫度 --，已修正） |

### Options 視窗（macOS 系統設定式側邊欄，最小 760x560）

| 視窗 | 狀態 | 設定項（原碼控件盤點） |
|---|---|---|
| FlipClockOptions | 完成／待驗證（macOS 刻意差異：系統設定式左側邊欄分類 + 分組卡片 + Liquid Glass 毛玻璃（GPUI Blurred vibrancy + 半透明卡片；無系統材質折射高光）、深/淺色跟隨系統、開關列、浮動玻璃按鈕列保留好/取消/套用語意、內容可捲動；滑桿分段點擊、下拉展開清單、時區 40 個 IANA） | 非系統時間+時區、日期格式、12/24 小時、顯示工作列圖示、Aero、大小滑桿、透明度滑桿、開機啟動、更新/靜默更新/更新頻率/立即檢查、語言、天氣分頁（地點搜尋 SearchBox+結果列表、覆寫位置名稱（使用者新增，原版無：非空取代資訊列顯示地區名稱、資料仍以選取位置抓取、留空顯示地區名稱，core location_name_override 預設空字串舊檔相容）、顯示天氣、動畫、音效、高低溫、體感、預報、附加資訊（風速/濕度單選）、供應商選擇、更新間隔、°F/°C、mph/kmh/m/s）、樣式選擇（8 種預覽）、Extras 安裝/刪除、About（版本/到期日/網站） |
| AnalogClockOptions | 完成／待驗證（同上） | 非系統時間+時區、工作列圖示、Aero、大小、透明度、顯示時鐘名稱+名稱、開機啟動、更新、語言、樣式、Extras、About |
| DualClockOptions | 完成／待驗證（同上） | 第一/第二時區、工作列圖示、Aero、大小、透明度、雙時鐘名稱、開機啟動、更新、語言、樣式、Extras、About |

## Weather（`Widgets/Weather` → `htchome-weather`，本階段僅骨架）

| 樣式 | 原版尺寸 | 狀態 |
|---|---|---|
| WeatherLarge | 300x480 | 未開始 |
| WeatherMedium | 180x255 | 未開始 |
| WeatherSmall | 195x110 | 未開始 |
| WeatherMetro | 320x450 | 未開始 |

- 右鍵選單：Demo（Large: Clear/Rain/Lightning；Metro: Clear）、Refresh、Pin、TopMost、Options、Close — 未開始
- 動畫天氣圖示（WeatherIcons：Sun / SomeClouds / MostlyCloudy，IAnimatedWeatherIcon）— 未開始
- 天氣動畫影片（18 支 mp4 擴充）與音效 — 未開始
- Options（520x480）：工作列圖示、Aero、大小、透明度、開機啟動、更新、語言、地點搜尋、音效、體感、濕度/風速（ShowHW）、供應商、更新間隔、溫度/風速單位、樣式（Metro/Large/Medium/Small）、Extras、About — 未開始
- Overlay icon（EnableOverlayIcon，工作列覆蓋圖示）— 未開始

## News（`Widgets/News` → `htchome-news`，本階段僅骨架）

| 樣式 | 原版尺寸 | 狀態 |
|---|---|---|
| ClassicNews | 320x410 | 未開始 |
| ModernNews | 320x410 | 未開始 |
| ModernNewsWide | 550x250 | 未開始 |
| （Styles.Small 無對應視窗） | — | 原版即無 |

- RSS/Atom feed 解析（Domain/Feed、RssFeedItem、AtomFeedItem、NewsLine）、預設 feed 為 htchome releases.atom — 未開始（預設值已寫入設定）
- FeedItem / ModernFeedItem 進場動畫（opacity/scale、逐項延遲）、點擊開預覽（PreviewWindow 450x395 / ShowPreviewInBrowser）— 未開始
- 輪播間隔 NewsInterval（30 秒）、MaxItems（50）、CompactMode、Refresh/Clear — 未開始
- 右鍵選單：Refresh、Clear、Pin、TopMost、Options、Close — 未開始
- Options（520x480）：Feed URL 新增/列表/移除、瀏覽器預覽、新聞頻率、緊湊模式、工作列圖示、大小、透明度、旋轉（RotationSlider）、開機啟動、更新、語言、樣式（Classic/Modern/Wide）、Extras、About — 未開始

## Photos（`Widgets/Photos` → `htchome-photos`，本階段僅骨架）

| 視窗 | 狀態 | 備註 |
|---|---|---|
| Stack（照片堆疊） | 未開始 | StackControl、隨機/自動切換（SwitchInterval 5 分）、角度 Angle |
| PhotoWindow | 未開始 | PhotoControl 300x300 |
| Options（520x480） | 未開始 | 照片資料夾 PicPath、隨機切換、自動切換+間隔、工作列圖示、大小、透明度、旋轉、開機啟動、更新、語言、Extras、About |

- 右鍵選單：Test、SetAsWallpaper、Pin、TopMost、Options、Close — 未開始（設為桌布需 macOS 對應實作）
- 預設照片資料夾：原版 Windows 桌布資料夾，Rust 版預設 `~/Pictures`（差異）

## 已知與原版差異（刻意或尚未處理）

1. 預設供應商 OpenMeteo + 預設地點臺北（原版 MSN + 無地點、顯示 SetupLocation 提示）。MSN 已移植，是否恢復原版預設待使用者決定。
2. 設定檔改 JSON 存 `~/Library/Application Support/HTC Home/`（原版 XML 存程式目錄）；`-c` 自訂 config 同為 JSON。
3. FlipTab 翻頁依 Sense 影片復刻（透視 strip 投影近似真 3D，GPUI 無透視變換）；Modern/Wide/Sense4/NoWeather 已共用翻頁狀態機，Sense4/Modern/Wide 另共用天氣動畫 overlay（NoWeather 無天氣，不套用）。
4. 天氣動畫粒子位置確定性 hash、單次播放（原版各粒子有限次數重複，此處每輪序列內各落下/移動一次；RainCloud 35s 淡出照原版）；雨刷一律加入（原版僅 Top<=10）。
5. 字型：FlipClock 用 Droid Sans，其他樣式用 Droid Sans Mono Light（XAML 指定），兩者不一致保留。
6. Options 滑桿為分段點擊、下拉為展開清單、時區為 40 個 IANA（原版 Windows 時區清單；Dual/Analog 另接受 Windows 時區 id）；介面字串內建繁體中文（台灣）翻譯（Options 全部、右鍵選單、menu bar、托盤選單、About/Extras/提示訊息；zh-* 語言用繁中、術語對齊 macOS 繁中版，如一般/外觀/設定/重新整理；其他語言維持英文），共用框架在 htchome-ui::settings_ui 供其他 widget Options 共用；Aero/Proxy/軟體渲染無 macOS 對應。
7. 更新檢查無伺服器（Check now 明說無法檢查）；Extras 安裝至 Application Support（原版程式目錄），供應商/動畫擴充動態載入未做。
8. Pin 不可拖 + 所有 Space（原版僅防拖曳；2026-12-19 移除桌面層級，見下）；透明度下限 0.05；menu bar 圖示左鍵開選單（原版啟動視窗）；搜尋結果溫度僅 MSN/Wttr 有（OpenMeteo 無）。
9. Weather / News / Photos 僅骨架佔位畫面。
10. 打包 .app 未簽章/未公證；圖示由原 .ico 轉 .icns；binary 因嵌入音效/資產約 33–35MB（Universal 68MB）。
11. 介面視覺是否與原版一模一樣，待使用者實機目視確認（SSH 無法截圖）。
12. 使用者要求的新增項（原版沒有）：日期格式「M月d日, ddd」；Widget size 上限由原版 100% 放大為 200%（範圍 20%–200%）。
13. macOS Options 刻意差異（使用者要求）：Liquid Glass + 系統設定側邊欄版面取代原版頂部頁籤，繁體中文（台灣）翻譯內建；設定項與好/取消/套用語意不變。
14. Sense4 版面刻意偏離原版 XAML（使用者要求以預覽圖為準）：視窗 400x292/370（原版 500x200/275）、可見牌面 175.7x194.0、數字格 82.9x114.9（墨跡佔牌寬 89.2%）、資訊列與預報列改同寬黑列、高低溫橫式；量測與計算見 styles.rs render_sense4 註解。
15. FlipClock 預報展開高度 292（原版 280），修正溫度列底部裁切。

## 平台設定頁與 Windows build（2026-12-17）

- 設定頁依平台選主題（共用框架 `htchome-ui::settings_ui`）：macOS 為
  Liquid Glass + 系統設定版面；Windows 為 Windows 11 設定 app（WinUI3）
  樣式——NavigationView 導覽窗格（頂部搜尋框可過濾分類、選取 accent
  指示條+淺色底、單色圖示）、Mica 底色近似（淺灰藍/深灰）、圓角卡片、
  Segoe UI Variable Text、深/淺色跟隨系統。設定項、繁中翻譯、
  好/取消/套用語意兩平台相同。
- Windows 執行期：設定檔 `%APPDATA%\HTC Home\clock.json`、Extras 同目錄、
  音效 WinMM PlaySound（無子程序）、開機啟動登錄 Run 值、開啟連結 cmd start；
  所有子程序 CREATE_NO_WINDOW，四 exe release 為 GUI subsystem 無終端機，
  啟動失敗改寫 %TEMP% log + MessageBox。
  未簽章。
- Windows 平台行為（2026-12-18 接上，`platform/windows.rs` Win32 FFI，
  Windows 11 ARM64 VM 實測截圖驗證）：系統匣圖示（Shell_NotifyIcon、
  原版 clock_icon.ico、左鍵聚焦、右鍵選單含樣式/示範/重新整理/預報/
  釘選/置頂/設定/關於/Widget/關閉、TaskbarCreated 重建）、原生右鍵選單
  （TrackPopupMenuEx，項目與勾選對齊 macOS NSMenu，延後彈出避免
  巢狀迴圈重入）、置頂（SetWindowPos HWND_TOPMOST）、Pin（原版僅
  禁止拖曳：GPUI 把關 + subclass 攔截系統移動訊息；另補 GPUI Windows
  未實作的視窗拖曳，手動拖曳迴圈實測 dx/dy 正確、Pin 時不動）、
  透明度（WS_EX_LAYERED alpha，hover 不透明；實測 alpha=166 對應
  設定 0.65）、use_tray_icon 時 WS_EX_TOOLWINDOW 隱藏工作列按鈕。
  時鐘本體無邊框（移除 WS_CAPTION/WS_SYSMENU/WS_THICKFRAME 改
  WS_POPUP、DWM 邊框色 none/不圓角；設定頁保留正常外框）。
  Sense4WideFlipClock 視窗加左/右各 48、下方 32 透明留空
  （840x255、預報展開 840x333），內容尺寸/相對位置不變，天氣
  圖示與動畫不被視窗邊緣裁切（切換後視窗位置一次性右移 48）。
- macOS Dock 隱藏：use_tray_icon 時 activation policy Accessory
  （lsappinfo type=UIElement 實測），選單列圖示常駐且選單含
  設定/關於/Widget/關閉；--no-icon 時保留 Dock 圖示避免無入口。
- 設定關於頁長文字自動換行（內容區 w_full/min_w_0、路徑插入
  zero-width space 斷行），兩平台皆修；Windows 設定底部按鈕為
  確定（強調）/取消/套用右下對齊，macOS 維持取消/套用/好。
- Windows x64 交叉編譯（Mac 上，**已棄用**）：llvm-mingw（ucrt）+
  rustup target `x86_64-pc-windows-gnu`；GPUI D3D11 release shader 需
  fxc，改以 vkd3d-compiler 編譯 shaders.hlsl 為 DXBC .cso 並以
  `GPUI_SHADERS_DIR` 供應。產出 exe 雖為 PE32+ x86-64，但在
  Windows 11 VM 上啟動時 DirectX renderer 初始化失敗，無法使用。
- Windows 出貨改原生 MSVC 建置（2026-12-18，Windows 11 ARM64 VM
  實測 x64 與 ARM64 皆可編譯且執行正常）。前置：MSVC Build Tools +
  Windows SDK（dxc 編譯 GPUI shader）；ARM64 另需 LLVM `clang-cl`
  （aws-lc-sys）；x64 的 aws-lc-sys 需 NASM 或
  `AWS_LC_SYS_PREBUILT_NASM=1`。指令見 README「Windows 原生建置」。
- Windows 設定頁不顯示 macOS 用語：圖示切換 macOS 為 Dock/選單列，
  Windows 為「在系統匣顯示圖示（隱藏工作列按鈕）」，勾選套用即時生效；
  Aero 標籤 Windows 版不提 macOS。
- 交付物：`~/Desktop/HTC-Home-windows-x64.zip` 與
  `~/Desktop/HTC-Home-windows-arm64.zip`（原生 MSVC，4 exe + LICENSE +
  README.txt，Clock 完整、其餘骨架、未簽章）與
  `~/Desktop/HTC Home Clock.app`（macOS ARM64）。
- 2026-12-18 使用者錄影/截圖修正：右側溫度不跑出底板（Modern 右欄
  right106→118、Sense4 right26→34、FlipClock right12→18、Wide
  地點/狀況寬 180→170、Sense4Wide 高低溫右錨定；幾何測試以
  0.66em/字保守估寬斷言三位數溫度右緣在底板內）；設定下拉清單
  （含地點搜尋結果）on_scroll stop_propagation，滾輪只捲清單
  不連動設定頁；FlipClock 預報列改四角圓角（原僅下圓角）。
- FlipClockNoWeather 視窗高 180→156：根因 Windows GPUI img 高度依
  資產比例（base_default.png 452x272）使玻璃圖溢出底板下方形成
  空白；image_at 改 wrapper 明確寬高 + overflow_hidden + img
  size_full/ObjectFit::Fill（所有樣式受益），牌面緊貼底板下緣
  如預覽圖。
- Sense4WideFlipClock 設定預覽圖改英文介面實際畫面擷取
  （assets/previews/sense4wideflipclock_preview.png，507x205，2026-12-19 底框加寬後以英文畫面重拍
  白底；HTCHOME_CAPTURE_PNG 以 GPUI render_to_image 輸出主視窗，
  HTCHOME_CAPTURE_OPTIONS_PNG 輸出設定視窗，驗證用環境變數）。
- App 預設字體依語言 fallback 鏈（htchome-ui default_font，
  套主視窗 root 與設定頁 root）：繁體中文 PingFang TC（蘋方-繁）
  → Sarasa Gothic UI TC（更紗黑體 UI TC）→ Microsoft JhengHei UI
  （微軟正黑體 UI）→ Noto Sans CJK TC → Sans；拉丁語系
  Helvetica Neue → Segoe UI → Noto Sans → Arial → Sans。
  macOS 落第一順位；Windows 繁中落 Sarasa（若安裝）或微軟正黑體
  UI、拉丁落 Segoe UI。翻頁數字等原版專用字體（Droid Sans /
  Droid Sans Mono 內嵌）不變；原生選單（NSMenu /
  TrackPopupMenu）系統字體無法套用。
- 設定→一般→外觀新增「字型 / Font」下拉選單：第一項「預設 /
  Default」（上述依語言順序），其餘列舉系統已安裝字型 family
  （GPUI all_font_names，去重排序，清單可捲動且滾輪不連動頁面）。
  選自訂字型後套用時鐘資訊文字、缺字 fallback 預設鏈
  （2026-12-19 起不套用設定視窗，見下）。持久化欄位
  common.font_family（空字串 = 預設，舊設定檔相容）。

- 一鍵封裝（2026-12-18 新增）：`scripts/build-release.sh` 在 Mac
  執行，`--all`（預設）/`--mac`/`--windows`/`--out DIR`，產出
  `~/Desktop/HTC-Home-macOS-ARM64/HTC-Home-macOS-ARM64.dmg`、
  `HTC-Home-macOS-x86_64/...x86_64.dmg`、
  `HTC-Home-Windows-x64/...x64.zip`、
  `HTC-Home-Windows-ARM64/...ARM64.zip`（各含四 widget + LICENSE
  + 繁中 README，DMG 另含 Applications 捷徑），結尾印路徑/大小/
  SHA-256。macOS 由 `package-macos.sh all` +
  `package-macos-dmg.sh`（hdiutil UDZO）產生；Windows 經 SSH
  （`WINVM_SSH` 自動偵測 winvm alias 否則 TGi@100.105.132.51，
  `WINVM_DIR` 預設 C:/Users/TGi/htchome-v3-rust）同步原始碼到
  VM、執行 `package-windows.ps1 -Build`（原生 MSVC 雙架構編譯
  + ARM64 cargo test + 前置檢查 MSVC/SDK dxc/LLVM clang-cl/
  NASM 替代）後取回 ZIP；VM 連不上明確報錯、不產舊 ZIP。
  ps1 亦可在 VM 單獨執行（-Build/-SkipTests/-CopyToDesktop/
  -OutDir）作備援。
- 2026-12-18 22:30 實跑 `build-release.sh --mac` 產出兩個 DMG
  （含當日 22:10 最新修正）：ARM64 144,173,644 B
  sha256 6f35f48e30c549d33d6e289abed9075826f881090be8d59d07d5d74db25c394b；
  x86_64 144,812,635 B
  sha256 023ee79d402997517708988acd744c45d23af676626b8448cfed89ef706027a4。
  hdiutil verify VALID、掛載內容（四 .app + LICENSE + README +
  Applications 捷徑）與 lipo -archs（ARM64 版全 arm64、x86_64
  版全 x86_64）已驗證；未簽章/未公證，Gatekeeper 首次開啟需
  右鍵「打開」或移除 quarantine。
- 同日晚間 Windows VM 連不上（Muse 端 ssh winvm 回 tunnel proxy
  closed connection、Mac 本機連 100.105.132.51:22 timeout），
  Windows ZIP 未能重產，桌面分資料夾未建立、舊 ZIP 未動；
  `build-release.sh --windows` 錯誤路徑已實跑驗證（明確報錯、
  exit 1、不產出）。ps1 新參數僅靜態檢查（Mac 無 pwsh），
  待 VM 恢復後實跑 `-Build` 驗證並補上 Windows ZIP 記錄。

- 2026-12-18 22:43 VM 連線恢復後實跑 `build-release.sh --windows`
  完成 Windows 封裝（dogfood 一鍵 script）：同步原始碼到 VM、
  `package-windows.ps1 -Build` 原生 MSVC 雙架構編譯（x64 1m48s、
  ARM64 1m56s）、ARM64 `cargo test --workspace` 通過
  （clock 38 + core 21 + ui 2；Mac 為 clock 39，差 1 為平台限定
  測試），ZIP 取回桌面分資料夾：
  `~/Desktop/HTC-Home-Windows-x64/HTC-Home-Windows-x64.zip`
  79,077,447 B sha256
  bb71c8b6eaa2d679c6d347ee86ccb40b2839c6a8d9814878cc266bda720f02f2；
  `~/Desktop/HTC-Home-Windows-ARM64/HTC-Home-Windows-ARM64.zip`
  77,866,056 B sha256
  9fdb4fe06e83bc491bae5ffd14e540564b4c12146de30cd1b7d9fe4d1ac16e87。
  各含四 exe + LICENSE + 繁中 README.txt；PE 驗證：x64 四 exe
  machine=0x8664、ARM64 四 exe machine=0xAA64，全部 subsystem=2
  （GUI，無終端機視窗）。兩架構 clock exe 解壓啟動 14 秒存活
  （x64 為 ARM64 VM 模擬執行）；ARM64 以排程工作在互動桌面
  截圖驗證 Sense4 渲染（`~/htchome-windows-test/shot-release-arm64-sense4.png`，
  溫度在資訊列內、預報列圓角正常）。`HTCHOME_CAPTURE_PNG` 在
  Windows 上未產出檔案（render_to_image 失敗或視窗未建立，
  靜默忽略），視覺驗證改用互動桌面截圖。實跑中發現並修正
  script bug：函式在條件式呼叫時 set -e 不生效，mkdir/scp 失敗
  曾被吞掉印出假成功；`build-release.sh` 各步驟改顯式檢查
  失敗即停（編譯失敗不取回舊 ZIP），`package-windows.ps1` 加
  UTF-8 輸出避免經 SSH 繁中亂碼。Mac 公鑰一次性設定完成：
  Mac 既有 `~/.ssh/id_ed25519.pub` 已加入 VM
  `C:\ProgramData\ssh\administrators_authorized_keys`
  （TGi 為管理員），Mac→VM 免密登入已驗證。未驗證：實體 x64
  Windows 機、SmartScreen（未簽章）、Weather/News/Photos 骨架。

## 2026-12-19 macOS 三項修正（FPS / 點擊浮起 / 字型範圍）

- 動畫 FPS：新增診斷 `HTCHOME_FPS_LOG=1`（stderr）或
  `HTCHOME_FPS_LOG=<path>`（append 檔案；未設定零成本），記錄
  動畫期間 render 幀間隔與元素樹 build 耗時，每 5 秒/動畫結束
  輸出平均 FPS、p50/p95/p99/max、>25ms 掉幀比例。量測環境：
  Mac Studio、顯示器 G34WQC 3440x1440@144Hz（鏡像第二台
  100Hz）、release build、隔離 config、Sense4Wide + Rain Demo。
  修正前（16ms sleep ticker）：scale 0.90 平均 53.3/53.7 FPS、
  scale 2.00 平均 53.1/53.4 FPS，p50 幀間隔 20.82ms（恰為
  144Hz 的 3 個 vsync），build 平均僅 0.13–0.15ms——瓶頸不是
  渲染成本，而是 sleep ticker 與 vsync 錯位使 GPUI 幀節奏被
  量化到 3 個 vsync。改為 render 時 `request_animation_frame()`
  對齊 GPUI CADisplayLink（動畫中才鏈式請求、靜止不空轉；
  分鐘/整點翻頁在 observe_time/flip_time 後判斷以啟動幀鏈）後：
  scale 0.90 平均 126.8–131.6 FPS、scale 2.00 平均
  136.4–138.3 FPS、p50 6.95ms（144Hz）、p95 約 13.9ms、
  掉幀（>25ms）0–0.5%；FlipClock + HTCHOME_FLIP_DEMO（每秒
  翻頁）+ Rain Demo 平均 115.7–119.6 FPS；啟動翻頁單獨
  127.7 FPS。皆遠高於 60 FPS 目標。主觀流暢度待使用者實測。
- 點擊浮起：根因 Pin 時 NSWindow level=-1（桌面層級，低於
  一般視窗），點選無法蓋過其他視窗（使用者設定 pin=true、
  top_most=false、隱藏 Dock；CGWindowList 實測舊版主視窗
  layer=-1）。修正：Pin 回歸原版語意僅禁止拖曳（+ 所有 Space
  collection behavior），level 維持 normal(0)；TopMost 仍
  floating(3)。另左/右鍵按下時 `bring_to_front`：NSApp
  activateIgnoringOtherApps + makeKeyAndOrderFront（Accessory
  app 點選不一定啟動）。新版 CGWindowList 實測 layer=0 且為
  一般視窗最上層；SSH 合成點擊（CGEventPost）無效（權限），
  實際點選浮起待使用者實測。Windows 點選自然浮起，不變。
- 字型範圍與預覽：自訂字型只套用時鐘資訊文字（日期、氣溫/
  高低溫/預報列、地點、天氣狀況/濕度/風速，含 DualClock
  城市名/溫度、Analog 日期/時鐘名稱；htchome-ui `info_font`，
  各樣式 root 套用），設定視窗全部文字回預設字型鏈；「預設」
  時資訊文字維持 Droid Sans / Droid Sans Mono Light、缺字
  fallback 預設鏈；翻頁數字為圖片不受影響。字型下拉每項右側
  附該字型渲染的預覽樣本「AaBb 123 21° 字型預覽」（名稱與
  一般文字維持預設字型；「預設」項以預設鏈渲染；缺字 fallback
  不顯示豆腐；滾輪 stop_propagation 保留）。系統字型 249
  family，樣本短且 GPUI 快取 text layout，開啟清單截圖驗證
  無卡頓跡象（Georgia 隔離設定：時鐘資訊文字換 Georgia、
  繁中 fallback 蘋方-繁，設定視窗維持預設字型，下拉預覽各
  字型可辨；截圖 ~/workspace/htchome-shots/font-*.png）。
  字型邏輯為共用程式碼，Windows 下次打包自動生效。
- 測試：Mac clock 39 + core 21 + ui 3（新增 info_font 測試），
  clippy 0 警告、fmt 通過。

### 2026-12-19 下拉清單 overlay + Windows app icon

- 下拉清單被底部按鈕列遮住（Windows 截圖回報，macOS 同構）：
  根因是清單在文件流內展開、位於設定頁捲動容器中，按鈕在
  視窗底部附近時清單超出捲動視口被裁切（按鈕列在流內其下）。
  修正：所有下拉（時區/日期格式/語言/供應商/字型）與地點
  搜尋結果清單改 deferred + anchored overlay——貼齊按鈕下方
  展開、下方空間不足自動向上展開、浮在內容與底部按鈕列之上
  且不受捲動容器裁切；按鈕 bounds 由 canvas prepaint 每幀
  捕捉。清單高度上限（180/搜尋 220）、內部捲動
  stop_propagation、點選關閉行為不變；頁面捲動時自動關閉
  下拉（overlay 為視窗座標，捲動後與按鈕脫節）。清單底色改
  不透明 popover_bg（macOS 半透明卡片色會透出後方文字）。
  點外關閉原先即不存在，維持原行為。Mac 截圖驗證：字型下拉
  向上展開完整可見、日期格式下拉向下 overlay
  （~/workspace/htchome-shots/dropdown-*-mac.png）。
- Windows 工作列不顯示原版 app icon：根因是 exe 未嵌入 icon
  資源且 GPUI 視窗未設 WM_SETICON。四個 app crate 各加
  build.rs + app.rc（embed-resource，僅 windows target），
  分別嵌入原版 clock/weather/news/photos icon（assets/icons，
  含 16/32/48/256）；Clock 主視窗與設定視窗另送 WM_SETICON
  （ICON_SMALL/ICON_BIG，原版 clock_icon.ico 經
  CreateIconFromResourceEx），工作列按鈕/Alt-Tab/標題列顯示
  原版圖示。macOS build/test 不受影響。
