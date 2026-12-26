# HTC Home v3 — Rust + GPUI 重寫

把原版 `../v3`（HTC Home 3.x，.NET Framework 4.8 WPF）以 Rust + GPUI 重寫，
目標功能與介面與原版一模一樣，並可編譯成 macOS ARM64 與 x86_64 的 .app。
原版目錄不修改；本目錄為全新專案。

> **目前進度：第二階段（Clock 補齊）。** Clock 13 種樣式（原版 8 種 + Sense4Wide、Glass、GlassWide、HyperGlass、HyperGlassWide 五種新增；HyperGlass 底版為平台真玻璃，macOS 26+ NSGlassEffectView，Windows 以 rf-glass（MIT，見 NOTICE.md）擷取+shader overlay 實作、失敗 fallback 自繪 Glass；玻璃效果只由樣式決定，無 Aero 開關，另有 HyperGlass 效果濃度滑桿）、Options 視窗、右鍵選單、
> 翻頁/天氣動畫與音效、MSN/OpenMeteo/Wttr 三家天氣供應商、置頂/Pin/透明度/縮放/
> 位置記憶（含多螢幕所在螢幕記憶）/開機啟動/menu bar 圖示皆已實作；Weather / News / Photos 仍為骨架。
> 完整對照、已知差異與未完成清單見 [PARITY.md](PARITY.md)；
> 介面視覺是否與原版一致待實機目視確認，請勿宣稱已完全一致。

## 專案結構

```
v3-rust/
├── Cargo.toml                  # workspace
├── PARITY.md                   # 與原版逐項對照的驗收清單（完成狀態）
├── NOTICE.md                   # 第三方授權標示（Windows rf-glass，MIT）
├── assets/                     # 複製自原版的 png/字型/ico（來源與授權見 assets/NOTICE.md）
├── scripts/build-release.sh     # 一鍵封裝（四平台，見「一鍵封裝」）
├── scripts/package-macos.sh     # macOS 雙架構 + Universal .app 打包
├── scripts/package-macos-dmg.sh # macOS DMG（ARM64 / x86_64）
├── scripts/package-windows.ps1  # Windows 原生 MSVC 編譯 + ZIP 打包
├── scripts/build-windows-x64.bat   # Windows x64 一鍵建置（雙擊）
├── scripts/build-windows-arm64.bat # Windows ARM64 一鍵建置（雙擊）
└── crates/
    ├── htchome-core/           # 共用核心：設定、天氣模型、三家天氣供應商
    ├── htchome-ui/             # 共用 GPUI 元件與嵌入資產
    ├── htchome-clock/          # Clock widget（13 樣式 + Options + 動畫 + 平台整合）
    ├── htchome-weather/        # Weather widget（骨架）
    ├── htchome-news/           # News widget（骨架）
    └── htchome-photos/         # Photos widget（骨架）
```

## 建置與執行

前置：Rust（rustup）、macOS Command Line Tools 即可（不需完整 Xcode；
GPUI 使用 `runtime_shaders` + `font-kit`，與 ssh-key-manager 相同設定）。

```sh
cargo test --workspace            # 全部單元測試（設定/天氣解析/樣式/動畫/平台）
cargo run -p htchome-clock        # 執行 Clock（依設定樣式開窗）
cargo run -p htchome-core --example fetch_weather -- msn Taipei  # 驗證供應商真實抓取（openmeteo|msn|wttr）
```

Clock 設定存於 `~/Library/Application Support/HTC Home/clock.json`
（首次執行不存在時用預設值：OpenMeteo、臺北、24 小時制、20 分鐘更新天氣；
與原版預設 MSN + 無地點不同，見 PARITY.md 差異清單）。
右鍵選單可開 Options 視窗編輯全部設定並即時套用；亦支援原版 `-c <config>` 自訂設定檔參數。

文字輸入（地點搜尋、時鐘名稱）使用 gpui-kit 1.0.0 的 Input 元件
（`gpui-pre` 後端即官方 GPUI 0.3.0；繁中 IME 已在 ssh-key-manager spike 實測），
因 GPUI 本身無輸入框。代價是相依套件數增加（Cargo.lock 約 +143 條目）。

## macOS 雙架構打包

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin   # 只需一次
scripts/package-macos.sh            # 預設打包 clock
scripts/package-macos.sh all        # 打包四個 widget
scripts/package-macos.sh weather    # 打包單一 widget
```

產出（腳本可重跑）：

- `dist/macos-arm64/HTC Home Clock.app`（Apple Silicon）
- `dist/macos-x86_64/HTC Home Clock.app`（Intel）
- `dist/macos-universal/HTC Home Clock.app`（lipo 合併 Universal 2）

每個 .app 含 Info.plist、由原版 .ico 轉出的 AppIcon.icns、assets 與 LICENSE。
未簽章/未公證：首次開啟請右鍵「打開」，或執行
`xattr -dr com.apple.quarantine "dist/macos-arm64/HTC Home Clock.app"`。

## 一鍵封裝（四平台）

在 Mac 上執行，產生四個平台封裝並分資料夾存放（預設桌面）：

```sh
scripts/build-release.sh              # 全部：macOS DMG x2 + Windows ZIP x2
scripts/build-release.sh --mac        # 只產 macOS DMG
scripts/build-release.sh --windows    # 只產 Windows ZIP
scripts/build-release.sh --out ~/releases   # 自訂輸出目錄
scripts/build-release.sh --help       # 完整說明
```

產物位置（`--out` 時改在其目錄下）：

- `~/Desktop/HTC-Home-macOS-ARM64/HTC-Home-macOS-ARM64.dmg`
- `~/Desktop/HTC-Home-macOS-x86_64/HTC-Home-macOS-x86_64.dmg`
- `~/Desktop/HTC-Home-Windows-x64/HTC-Home-Windows-x64.zip`
- `~/Desktop/HTC-Home-Windows-ARM64/HTC-Home-Windows-ARM64.zip`

每個封裝皆含四個 widget（Clock 功能完整，Weather / News / Photos
目前為骨架佔位）+ LICENSE + 繁中 README；DMG 另含 Applications
捷徑可拖放安裝。script 結束時會印出每個產物的路徑、大小與
SHA-256。前置檢查（cargo、Apple 雙架構 rustup target、hdiutil）
不通過會先給安裝提示再退出。

Windows 部分不在 Mac 交叉編譯（交叉編譯產物在真 Windows 開不
起來，原因見「Windows 原生建置」），而是把原始碼同步到 Windows
VM、在 VM 內原生 MSVC 編譯打包後取回 ZIP。連線設定：

- 環境變數 `WINVM_SSH` 指定 SSH 目標；未設時自動偵測
  `~/.ssh/config` 的 `winvm` alias，否則用 `TGi@100.105.132.51`。
  例：`WINVM_SSH=TGi@100.105.132.51 scripts/build-release.sh --windows`
- `WINVM_DIR` 指定 VM 上專案目錄（預設 `C:/Users/TGi/htchome-v3-rust`）。
- 一次性設定：把 Mac 的 SSH 公鑰（`~/.ssh/id_ed25519.pub`，沒有
  就先 `ssh-keygen -t ed25519`）加入 VM 的 authorized_keys，確保
  `ssh TGi@100.105.132.51 hostname` 可免密碼登入（script 用
  BatchMode，不會跳密碼提示）。注意：TGi 是管理員帳號時，Windows
  OpenSSH 讀的是 `C:\ProgramData\ssh\administrators_authorized_keys`
  （2026-12-18 實測，權限需維持僅 Administrators/SYSTEM 可存取）；
  非管理員帳號才用 `C:\Users\<使用者>\.ssh\authorized_keys`。
  VM 需開機且 Tailscale 已連線。此一次性設定已於 2026-12-18 完成
  （Mac 既有 id_ed25519.pub 已加入 administrators_authorized_keys），
  之後在 Mac 直接跑 script 即可。
- VM 連不上時 script 會明確報錯並以非零狀態結束，不會拿舊 ZIP
  冒充新版。備援：進 VM 在專案目錄手動執行
  `powershell -ExecutionPolicy Bypass -File scripts\package-windows.ps1 -Build -CopyToDesktop`，
  會編譯、跑測試、打包並經 Parallels share 放到 Mac 桌面分資料夾；
  `-OutDir <目錄>` 可改放指定目錄，`-SkipTests` 略過測試。
- 在 Windows 本機（實體機或 VM）只建單一架構：雙擊
  `scripts\build-windows-x64.bat`（x86-64）或
  `scripts\build-windows-arm64.bat`（ARM64），會檢查
  cargo/rustup target（缺 target 自動安裝）、MSVC、Windows SDK，
  ARM64 另檢查 LLVM clang-cl、x64 無 NASM 時自動用
  `AWS_LC_SYS_PREBUILT_NASM=1`，然後呼叫
  `package-windows.ps1 -Build -Arch x64|arm64` 編譯、測試、打包，
  ZIP 產出於 `dist\windows\`。命令列可用 `/nopause`（結束不暫停）、
  `/skiptests`（略過測試）。

所有產物未簽章/未公證：macOS 首次開啟請右鍵「打開」或執行
`xattr -dr com.apple.quarantine "<.app 路徑>"`；Windows
SmartScreen 可能警告，選「其他資訊 → 仍要執行」。

## Windows 原生建置（x64 / ARM64）

Windows 出貨版必須在 Windows 上以原生 MSVC 建置。Mac 交叉編譯
（llvm-mingw + vkd3d 產生的 DXBC shader）產出的 exe 在 Windows 上
啟動時 DirectX renderer 初始化失敗，無法使用，不要再以交叉編譯打包出貨。

前置需求：

- Rust（rustup），並加入目標：
  `rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc`
- MSVC Build Tools（Visual Studio Build Tools，含 C++ 工作負載）
- Windows SDK（GPUI D3D11 shader 以 SDK 的 `dxc` 編譯，缺 SDK 會建置失敗）
- ARM64 目標另需 LLVM（`clang-cl`，供 aws-lc-sys 編譯；安裝後確認
  `clang-cl` 在 PATH 中）
- x64 目標的 aws-lc-sys 需要 NASM；不想安裝 NASM 可改設環境變數
  `AWS_LC_SYS_PREBUILT_NASM=1` 使用預編譯版本

```powershell
cargo build --release --workspace --target x86_64-pc-windows-msvc
cargo build --release --workspace --target aarch64-pc-windows-msvc
```

產出 exe 在 `target\<target>\release\`（htchome-clock / weather / news /
photos）。exe 未簽章，Windows SmartScreen 可能跳出警告，需選
「其他資訊 → 仍要執行」。Weather / News / Photos 目前仍為骨架。

Clock 的 Windows 平台行為：系統匣圖示與原生右鍵/系統匣選單、
永遠置頂、Pin 釘選（不可拖曳）、透明度與 hover 不透明、工作列
按鈕顯示/隱藏（設定→一般→外觀「在系統匣顯示圖示」）皆已接
Windows API。時鐘本體無邊框、release 啟動無終端機視窗
（GUI subsystem，音效以 WinMM 直接播放、子程序皆
CREATE_NO_WINDOW）。macOS 可隱藏 Dock 圖示常駐選單列
（設定→一般→外觀關閉「在 Dock 中顯示圖示」）。

Clock 其他行為（2026-12-19）：翻頁/天氣動畫以 display link
對齊螢幕更新率出幀（144Hz 螢幕實測約 115–138 FPS；診斷可設
`HTCHOME_FPS_LOG=1` 輸出幀統計到 stderr，或設為檔案路徑
append）；Pin 僅禁止拖曳，點選時鐘會浮到其他視窗之上
（永遠置頂開啟時維持最上層；macOS 版跟隨一般桌面 Space，
其他 app 全螢幕播放影片時自動隱藏、退出全螢幕後恢復，
不會蓋住全螢幕影片；睡眠喚醒或螢幕重接後若系統搬移
時鐘位置，會自動移回保存位置）；設定→一般→外觀的自訂字型只
套用時鐘資訊文字（日期、氣溫、地點、天氣資訊等），不套用
設定視窗，下拉選單每項附該字型的預覽樣本。HyperGlass/
HyperGlassWide 另有「HyperGlass 效果濃度」滑桿（設定
`hyper_glass_opacity` 0..1、預設 0，GPUI 深藍灰 tint 疊層，
兩平台一致，調高提高亮背景下白字可視度）。Sense4Wide/
GlassWide/HyperGlassWide 溫度單位為 ℃/℉ 半字級上標
（其他樣式維持 °），天氣圖示放大至 192 並左移、高低溫
與大溫度同行底部對齊；FlipClock/ModernFlipClock 溫度
上移不再貼底，Modern 預報展開視窗高 320。
2026-12-21：Windows HyperGlass 預報列改與主面板相同的
rf-glass shape（雙 overlay），修正預報列比主底版亮的顏色
不均勻；時鐘資訊文字（日期/溫度/地點/預報等，全部樣式）
統一放大 12%，翻頁數字與設定視窗文字不變。Wide 系列預報列文字與天氣圖示、
額外天氣資訊（風速/濕度）文字再放大約 18%，預報面板
同步加高；Sense4Wide 家族風速/濕度列頂部與目前溫度
頂部對齊。

## 授權

Apache License 2.0（與原專案相同），見 [LICENSE](LICENSE)；
複製資源的來源標示見 [assets/NOTICE.md](assets/NOTICE.md)；
Windows HyperGlass 使用的 rf-glass（MIT）標示見 [NOTICE.md](NOTICE.md)。
