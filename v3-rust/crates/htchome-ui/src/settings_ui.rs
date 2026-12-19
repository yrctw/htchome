//! 設定頁共用框架，依平台選主題（四個 widget 的 Options 共用）：
//! 左側邊欄分類導覽 + 右側分組卡片內容、深色/淺色跟隨系統外觀、
//! 繁體中文（台灣）內建翻譯機制。
//!
//! macOS：系統設定式版面 + Liquid Glass 近似（視窗背景以 GPUI
//! `WindowBackgroundAppearance::Blurred` vibrancy 呈現毛玻璃，
//! 卡片/側邊欄疊半透明色、細邊框高光與圓角；GPUI 無法直接取得
//! 系統材質折射/高光，此為已知限制，見 PARITY.md）。
//! Windows：Windows 11 設定 app（WinUI3）樣式——NavigationView
//! 導覽窗格（搜尋框、分類+圖示、選取 accent 指示條+淺色底）、
//! Mica 材質底色近似（淺灰藍/深灰）、圓角卡片列。設定項、
//! 翻譯、好/取消/套用語意兩平台相同。字型依語言 fallback 鏈
//! （見 `default_font`），兩平台共用同一順序。

use gpui::{Div, Font, FontFallbacks, Rgba, WindowAppearance, div, prelude::*, px, rgba};

/// 是否使用繁體中文介面（zh-TW / zh-HK / zh-MO 與其他 zh-* 皆用繁中翻譯；
/// 原版語言選項保留，切換語言即切換介面語言）。
pub fn is_zh(language: &str) -> bool {
    language.to_ascii_lowercase().starts_with("zh")
}

/// 內建翻譯：依語言回傳英文或繁體中文（台灣）字串，不依賴外部檔案。
pub fn tr<'a>(language: &str, en: &'a str, zh_tw: &'a str) -> &'a str {
    if is_zh(language) { zh_tw } else { en }
}

/// 系統語言是否為繁體中文地區（zh-TW/zh-HK/zh-MO），供預設語言判斷。
pub fn system_prefers_zh_tw() -> bool {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(var) {
            let lower = value.to_ascii_lowercase();
            if lower.starts_with("zh_tw")
                || lower.starts_with("zh_hk")
                || lower.starts_with("zh_mo")
            {
                return true;
            }
            if !lower.is_empty() {
                return false;
            }
        }
    }
    // macOS GUI app 通常無 LANG；預設繁體中文（原版語言選項可切換）。
    true
}

/// 是否為 Windows 版面（WinUI3）；macOS 為 Liquid Glass。
pub const IS_WINDOWS: bool = cfg!(target_os = "windows");

/// App 預設字體 fallback 鏈（依介面語言，順序即優先序；名稱為
/// 系統實際 family name）：
/// - 繁體中文：蘋方-繁 PingFang TC → 更紗黑體 UI TC
///   Sarasa Gothic UI TC → 微軟正黑體 UI Microsoft JhengHei UI
///   → Noto Sans CJK TC → Sans
/// - 拉丁語系：Helvetica Neue → Segoe UI → Noto Sans → Arial → Sans
///
/// 平台實際落點：macOS 有 PingFang TC / Helvetica Neue 用第一順位；
/// Windows 無此二者，繁中依序落到（若有安裝）Sarasa Gothic UI TC、
/// 否則 Microsoft JhengHei UI，拉丁落到 Segoe UI。鏈尾 "Sans" 為
/// 通用名，平台無此 family 時 GPUI 再以系統字體補缺字。
/// 套用範圍：設定頁與 App 一般文字（自訂字型不套用設定頁，
/// 見 [`info_font`]）；原生選單（macOS NSMenu、Windows
/// TrackPopupMenu）由系統繪製、使用系統字體，無法套用。
pub fn default_font_chain(language: &str) -> &'static [&'static str] {
    if is_zh(language) {
        &[
            "PingFang TC",
            "Sarasa Gothic UI TC",
            "Microsoft JhengHei UI",
            "Noto Sans CJK TC",
            "Sans",
        ]
    } else {
        &["Helvetica Neue", "Segoe UI", "Noto Sans", "Arial", "Sans"]
    }
}

/// 依語言與自訂字型組 GPUI Font，套在視窗 root 元素上即由
/// 子元素繼承。`custom` 為設定「字型」下拉選單選值：空字串
/// （「預設」）用語言鏈（鏈首 family、其餘 fallbacks）；非空
/// 時以該 family 為主、缺字 fallback 到完整預設鏈。
pub fn default_font(language: &str, custom: &str) -> Font {
    let chain = default_font_chain(language);
    let custom = custom.trim();
    if custom.is_empty() {
        Font {
            family: chain[0].into(),
            fallbacks: Some(FontFallbacks::from_fonts(
                chain[1..].iter().map(|name| name.to_string()).collect(),
            )),
            ..Font::default()
        }
    } else {
        Font {
            family: custom.to_string().into(),
            fallbacks: Some(FontFallbacks::from_fonts(
                chain.iter().map(|name| name.to_string()).collect(),
            )),
            ..Font::default()
        }
    }
}

/// 時鐘資訊文字字型（日期、氣溫/高低溫/預報、地點、天氣狀況/
/// 濕度/風速、DualClock 城市名/溫度、Analog 日期/時鐘名稱等；
/// 翻頁數字為圖片資產，不受影響）。
///
/// 自訂字型（設定「字型」下拉）只套用此範圍，不套用設定視窗
/// （使用者 2026-12-19 指定）。`custom` 非空時以該 family 為主、
/// 缺字 fallback 完整預設鏈；空字串（「預設」）維持原版樣式
/// 專用字體 `default_family`（FlipClock 用 Droid Sans、其他
/// 樣式用 Droid Sans Mono），缺字同樣 fallback 預設鏈（繁中
/// 文字因此以蘋方-繁等顯示，與前版一致）。
pub fn info_font(language: &str, custom: &str, default_family: &str) -> Font {
    let chain = default_font_chain(language);
    let custom = custom.trim();
    let family = if custom.is_empty() {
        default_family
    } else {
        custom
    };
    Font {
        family: family.to_string().into(),
        fallbacks: Some(FontFallbacks::from_fonts(
            chain.iter().map(|name| name.to_string()).collect(),
        )),
        ..Font::default()
    }
}

/// 設定頁主題色（深/淺色；macOS 對照系統設定、Windows 對照 WinUI3/Mica）。
#[derive(Debug, Clone, Copy)]
pub struct GlassTheme {
    pub dark: bool,
    /// 內容區底色（半透明，疊在 vibrancy 之上）。
    pub content_bg: Rgba,
    /// 側邊欄底色（較透的毛玻璃）。
    pub sidebar_bg: Rgba,
    /// 分組卡片底色。
    pub card_bg: Rgba,
    /// 卡片/列分隔線與細邊框。
    pub border: Rgba,
    /// 主文字。
    pub text: Rgba,
    /// 次要文字。
    pub secondary: Rgba,
    /// 強調色（系統藍）。
    pub accent: Rgba,
    /// 側邊欄選取底色。
    pub selection_bg: Rgba,
    /// 控制元件底色（下拉/輸入框/按鈕）。
    pub control_bg: Rgba,
    /// 滑桿未填滿軌道。
    pub track_bg: Rgba,
}

impl GlassTheme {
    /// 浮出清單（下拉/搜尋結果 overlay）底色：卡片色但不透明，
    /// 避免 macOS 半透明卡片讓後方文字透出影響閱讀。
    pub fn popover_bg(self) -> Rgba {
        let mut bg = self.card_bg;
        bg.a = 1.0;
        bg
    }

    pub fn from_appearance(appearance: WindowAppearance) -> Self {
        let dark = matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        if IS_WINDOWS {
            // WinUI3 / Mica 近似：淺色淺灰藍底、白卡片、accent 藍；
            // 深色深灰底、卡片略亮、accent 淺藍。
            return if dark {
                Self {
                    dark: true,
                    content_bg: rgba(0x202020ff),
                    sidebar_bg: rgba(0x202020ff),
                    card_bg: rgba(0x2c2c2cff),
                    border: rgba(0xffffff1f),
                    text: rgba(0xffffffff),
                    secondary: rgba(0xffffffb3),
                    accent: rgba(0x4cc2ffff),
                    selection_bg: rgba(0xffffff14),
                    control_bg: rgba(0x383838ff),
                    track_bg: rgba(0xffffff40),
                }
            } else {
                Self {
                    dark: false,
                    content_bg: rgba(0xf3f3f3ff),
                    sidebar_bg: rgba(0xeef2f8ff),
                    card_bg: rgba(0xffffffff),
                    border: rgba(0xe5e5e5ff),
                    text: rgba(0x1b1b1bff),
                    secondary: rgba(0x5d5d5dff),
                    accent: rgba(0x0067c0ff),
                    selection_bg: rgba(0x0000000d),
                    control_bg: rgba(0xffffffff),
                    track_bg: rgba(0x00000033),
                }
            };
        }
        if dark {
            Self {
                dark: true,
                content_bg: rgba(0x1e1e1ee6),
                sidebar_bg: rgba(0x2a2a2c99),
                card_bg: rgba(0x3a3a3cb3),
                border: rgba(0xffffff26),
                text: rgba(0xffffffff),
                secondary: rgba(0xebebf599),
                accent: rgba(0x0a84ffff),
                selection_bg: rgba(0x0a84ff59),
                control_bg: rgba(0x48484ab3),
                track_bg: rgba(0xffffff33),
            }
        } else {
            Self {
                dark: false,
                content_bg: rgba(0xf5f5f7e6),
                sidebar_bg: rgba(0xe8e8ed99),
                card_bg: rgba(0xffffffcc),
                border: rgba(0x0000001a),
                text: rgba(0x000000ff),
                secondary: rgba(0x3c3c4399),
                accent: rgba(0x007affff),
                selection_bg: rgba(0x007aff33),
                control_bg: rgba(0xffffffcc),
                track_bg: rgba(0x00000026),
            }
        }
    }
}

/// 側邊欄分類列：macOS 為圖示色塊 + 選取圓角底色（系統設定式）；
/// Windows 為 NavigationView 項目（單色圖示、選取時左側 accent
/// 指示條 + 淺色底）。
pub fn sidebar_item(
    theme: GlassTheme,
    icon: &'static str,
    icon_bg: u32,
    label: &str,
    selected: bool,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .rounded(px(if IS_WINDOWS { 4.0 } else { 8.0 }))
        .cursor_pointer()
        .bg(if selected {
            theme.selection_bg
        } else {
            rgba(0x00000000)
        })
        .hover(|style| style.bg(theme.selection_bg))
        .when(IS_WINDOWS, |row| {
            row.child(
                div()
                    .w(px(3.0))
                    .h(px(16.0))
                    .rounded(px(1.5))
                    .bg(if selected {
                        theme.accent
                    } else {
                        rgba(0x00000000)
                    }),
            )
        })
        .child(
            div()
                .w(px(22.0))
                .h(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .when(!IS_WINDOWS, |icon_div| icon_div.bg(rgba(icon_bg)))
                .text_color(if IS_WINDOWS {
                    theme.text
                } else {
                    rgba(0xffffffff)
                })
                .text_size(px(13.0))
                .child(icon),
        )
        .child(
            div()
                .text_size(px(13.0))
                .text_color(theme.text)
                .child(label.to_string()),
        )
}

/// 分組卡片容器（圓角、半透明、細邊框），內容列自行加入並以分隔線區隔。
pub fn group_card(theme: GlassTheme) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(if IS_WINDOWS { 8.0 } else { 12.0 }))
        .border_1()
        .border_color(theme.border)
        .bg(theme.card_bg)
        .px_3()
        .py_1()
}

/// 區段標題（macOS 系統設定式小標題；Windows 為 WinUI 區段標題）。
pub fn section_title(theme: GlassTheme, text: &str) -> Div {
    div()
        .mt_4()
        .mb_1()
        .px_1()
        .text_size(px(if IS_WINDOWS { 14.0 } else { 13.0 }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(if IS_WINDOWS {
            theme.text
        } else {
            theme.secondary
        })
        .child(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_selection() {
        assert_eq!(tr("zh-TW", "General", "一般"), "一般");
        assert_eq!(tr("zh-HK", "General", "一般"), "一般");
        assert_eq!(tr("en-US", "General", "一般"), "General");
        assert!(is_zh("zh-MO"));
        assert!(!is_zh("ru-RU"));
    }

    #[test]
    fn default_font_chain_by_language() {
        // 繁中鏈：蘋方-繁 → 更紗黑體 UI TC → 微軟正黑體 UI →
        // Noto Sans CJK TC → Sans（系統實際 family name）。
        assert_eq!(
            default_font_chain("zh-TW"),
            [
                "PingFang TC",
                "Sarasa Gothic UI TC",
                "Microsoft JhengHei UI",
                "Noto Sans CJK TC",
                "Sans",
            ]
        );
        assert_eq!(default_font_chain("zh-HK"), default_font_chain("zh-TW"));
        // 拉丁語系鏈：Helvetica Neue → Segoe UI → Noto Sans →
        // Arial → Sans。
        assert_eq!(
            default_font_chain("en-US"),
            ["Helvetica Neue", "Segoe UI", "Noto Sans", "Arial", "Sans"]
        );
        assert_eq!(default_font_chain("de-DE"), default_font_chain("en-US"));
        // Font 組裝（自訂空字串 = 預設）：鏈首 family、其餘
        // 依序 fallbacks。
        let zh = default_font("zh-TW", "");
        assert_eq!(zh.family.as_ref(), "PingFang TC");
        assert_eq!(
            zh.fallbacks.as_ref().unwrap().fallback_list(),
            [
                "Sarasa Gothic UI TC",
                "Microsoft JhengHei UI",
                "Noto Sans CJK TC",
                "Sans",
            ]
        );
        let en = default_font("en-US", "");
        assert_eq!(en.family.as_ref(), "Helvetica Neue");
        assert_eq!(
            en.fallbacks.as_ref().unwrap().fallback_list(),
            ["Segoe UI", "Noto Sans", "Arial", "Sans"]
        );
        // 自訂字型：該 family 為主，缺字 fallback 完整預設鏈。
        let custom = default_font("zh-TW", "Arial");
        assert_eq!(custom.family.as_ref(), "Arial");
        assert_eq!(
            custom.fallbacks.as_ref().unwrap().fallback_list(),
            [
                "PingFang TC",
                "Sarasa Gothic UI TC",
                "Microsoft JhengHei UI",
                "Noto Sans CJK TC",
                "Sans",
            ]
        );
        // 只有空白視同預設。
        assert_eq!(
            default_font("en-US", "  ").family.as_ref(),
            "Helvetica Neue"
        );
    }

    #[test]
    fn info_font_custom_only_for_clock_info() {
        // 預設：維持樣式專用 Droid，繁中缺字 fallback 預設鏈。
        let default = info_font("zh-TW", "", "Droid Sans Mono");
        assert_eq!(default.family.as_ref(), "Droid Sans Mono");
        assert_eq!(
            default.fallbacks.as_ref().unwrap().fallback_list(),
            [
                "PingFang TC",
                "Sarasa Gothic UI TC",
                "Microsoft JhengHei UI",
                "Noto Sans CJK TC",
                "Sans",
            ]
        );
        // 自訂：該 family 為主，缺字 fallback 完整預設鏈（不顯示豆腐）。
        let custom = info_font("zh-TW", "Georgia", "Droid Sans");
        assert_eq!(custom.family.as_ref(), "Georgia");
        assert_eq!(
            custom.fallbacks.as_ref().unwrap().fallback_list()[0],
            "PingFang TC"
        );
        // 設定頁字型不跟隨自訂：default_font 空自訂永遠是預設鏈。
        assert_eq!(default_font("zh-TW", "").family.as_ref(), "PingFang TC");
    }
}
