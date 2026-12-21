//! Windows 平台整合：系統匣圖示、原生右鍵/系統匣選單、置頂/Pin/透明度。
//!
//! 以原生 Win32 FFI 實作（不新增依賴）：
//! - 系統匣：隱藏的 top-level 訊息視窗 + `Shell_NotifyIconW`；
//!   `TaskbarCreated` 廣播（Explorer 重啟）時重建圖示。圖示取自原版
//!   `assets/icons/clock_icon.ico`（嵌入 binary，runtime 以
//!   `CreateIconFromResourceEx` 建立 HICON）。
//! - 選單：`TrackPopupMenuEx`（TPM_RETURNCMD），項目/勾選/繁中字串
//!   對齊 macOS NSMenu 與 menu bar；命令經既有佇列回 GPUI 主迴圈執行。
//!   右鍵選單以 PostMessage 延後彈出（離開 GPUI 事件處理），且選單
//!   追蹤期間命令 poll 暫停，避免巢狀訊息迴圈重入（macOS 曾 crash）。
//! - 置頂：`SetWindowPos` HWND_TOPMOST / HWND_NOTOPMOST。
//! - Pin：原版僅禁止拖曳。GPUI 左鍵拖曳已以 pin 旗標把關，另以
//!   `SetWindowSubclass` 攔截 WM_NCLBUTTONDOWN(HTCAPTION) 與
//!   WM_SYSCOMMAND(SC_MOVE/SC_SIZE) 做第二層防護。
//! - 透明度：WS_EX_LAYERED + `SetLayeredWindowAttributes` alpha
//!   （hover 時不透明、離開回到設定值；FlipClock 走動畫容器時 alpha=255）。
//! - 工作列圖示：use_tray_icon 時加 WS_EX_TOOLWINDOW 隱藏工作列按鈕
//!   （原版 ShowTaskbarIcon = !UseTrayIcon）。

#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::Mutex;

use gpui::Window;
use htchome_core::settings::ClockSettings;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{
    ALL_STYLES, DemoKind, TrayCommand, effective_opacity, find_sibling_widgets, push_tray_command,
    style_has_weather, style_label,
};
use crate::menu::{ContextMenuCommand, push_context_command};

type HWND = *mut c_void;
type HMENU = *mut c_void;
type HICON = *mut c_void;
type HINSTANCE = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type BOOL = i32;

const WM_DESTROY: u32 = 0x0002;
const WM_NCHITTEST: u32 = 0x0084;
const HTTRANSPARENT: LRESULT = -1;
const WM_NCLBUTTONDOWN: u32 = 0x00A1;
const WM_SYSCOMMAND: u32 = 0x0112;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_NULL: u32 = 0x0000;
const WM_APP: u32 = 0x8000;
const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
const WM_POP_PENDING_MENU: u32 = WM_APP + 2;
const WM_DRAG_WINDOW: u32 = WM_APP + 3;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
const WS_EX_APPWINDOW: isize = 0x0004_0000;
const WS_EX_LAYERED: isize = 0x0008_0000;
const GWL_EXSTYLE: i32 = -20;
const GWL_STYLE: i32 = -16;
// 無邊框：移除標題列/系統選單（關閉鈕）/邊框，改 WS_POPUP。
const WS_CAPTION: isize = 0x00C0_0000;
const WS_SYSMENU: isize = 0x0008_0000;
const WS_THICKFRAME: isize = 0x0004_0000;
const WS_MINIMIZEBOX: isize = 0x0002_0000;
const WS_MAXIMIZEBOX: isize = 0x0001_0000;
const WS_BORDER: isize = 0x0080_0000;
const WS_DLGFRAME: isize = 0x0040_0000;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWCP_DONOTROUND: u32 = 1;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const MB_ICONERROR: u32 = 0x10;

const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const HWND_TOPMOST: HWND = -1isize as HWND;
const HWND_NOTOPMOST: HWND = -2isize as HWND;

const LWA_ALPHA: u32 = 0x2;
const HTCAPTION: WPARAM = 2;
const SC_MOVE: WPARAM = 0xF010;
const SC_SIZE: WPARAM = 0xF000;

const MF_STRING: u32 = 0x0000;
const MF_SEPARATOR: u32 = 0x0800;
const MF_POPUP: u32 = 0x0010;
const MF_CHECKED: u32 = 0x0008;
const MF_GRAYED: u32 = 0x0001;
const TPM_RETURNCMD: u32 = 0x0100;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const TPM_BOTTOMALIGN: u32 = 0x0020;

const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NOTIFYICON_VERSION_4: u32 = 4;

const ID_DEMO_BASE: usize = 1001;
const ID_REFRESH: usize = 1010;
const ID_FORECAST: usize = 1011;
const ID_PIN: usize = 1012;
const ID_TOPMOST: usize = 1013;
const ID_OPTIONS: usize = 1014;
const ID_ABOUT: usize = 1015;
const ID_CLOSE: usize = 1016;
const ID_STYLE_BASE: usize = 1020;
const ID_WIDGET_BASE: usize = 1100;

#[repr(C)]
struct WNDCLASSEXW {
    cb_size: u32,
    style: u32,
    wnd_proc: Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>,
    cls_extra: i32,
    wnd_extra: i32,
    instance: HINSTANCE,
    icon: HICON,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: HICON,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct NOTIFYICONDATAW {
    cb_size: u32,
    hwnd: HWND,
    id: u32,
    flags: u32,
    callback_message: u32,
    icon: HICON,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    timeout_or_version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid_item: [u8; 16],
    balloon_icon: HICON,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: HMENU,
        instance: HINSTANCE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    fn PostMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> BOOL;
    fn SendMessageW(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> BOOL;
    fn IsWindow(hwnd: HWND) -> BOOL;
    fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    fn SetWindowPos(
        hwnd: HWND,
        insert_after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> BOOL;
    fn SetLayeredWindowAttributes(hwnd: HWND, key: u32, alpha: u8, flags: u32) -> BOOL;
    fn ClientToScreen(hwnd: HWND, point: *mut POINT) -> BOOL;
    fn GetCursorPos(point: *mut POINT) -> BOOL;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(menu: HMENU, flags: u32, id: usize, item: *const u16) -> BOOL;
    fn TrackPopupMenuEx(
        menu: HMENU,
        flags: u32,
        x: i32,
        y: i32,
        hwnd: HWND,
        params: *mut c_void,
    ) -> i32;
    fn DestroyMenu(menu: HMENU) -> BOOL;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn CreateIconFromResourceEx(
        bits: *const u8,
        size: u32,
        is_icon: BOOL,
        version: u32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> HICON;
    fn DestroyIcon(icon: HICON) -> BOOL;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, flags: u32) -> i32;
    fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    fn DestroyWindow(hwnd: HWND) -> BOOL;
    fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> BOOL;
    fn IsWindowVisible(hwnd: HWND) -> BOOL;
    fn GetWindow(hwnd: HWND, cmd: u32) -> HWND;
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(name: *const u16, module: HINSTANCE, flags: u32) -> BOOL;
}

/// 以 WinMM PlaySound 直接播放 wav（取代 PowerShell SoundPlayer
/// 子程序，避免跳出終端機視窗）。SND_ASYNC 不阻斷 UI。
pub fn play_wav_file(path: &std::path::Path) {
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_FILENAME: u32 = 0x0002_0000;
    let wide_path = wide(&path.to_string_lossy());
    // SAFETY: wide_path 在呼叫期間有效；SND_FILENAME 模式。
    unsafe {
        PlaySoundW(
            wide_path.as_ptr(),
            std::ptr::null_mut(),
            SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, value: *const c_void, size: u32) -> i32;
}

/// 無 console 時的錯誤對話框（啟動失敗不可靜默）。
pub fn message_box_error(message: &str) {
    // SAFETY: 字串在呼叫期間有效；hwnd null 為桌面。
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("HTC Home Clock").as_ptr(),
            MB_ICONERROR,
        );
    }
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *mut NOTIFYICONDATAW) -> BOOL;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn Sleep(ms: u32);
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(
        hwnd: HWND,
        proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT,
        id: usize,
        ref_data: usize,
    ) -> BOOL;
    fn DefSubclassProc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

struct PendingMenu {
    owner: usize,
    settings: ClockSettings,
    point: POINT,
    tray: bool,
}

#[derive(Default)]
struct WinState {
    msg_hwnd: usize,
    main_hwnd: usize,
    tray_enabled: bool,
    tray_added: bool,
    icon: usize,
    icon_big: usize,
    taskbar_created: u32,
    settings: Option<ClockSettings>,
    pinned: bool,
    subclassed: usize,
    pending: Option<PendingMenu>,
    pending_drag: Option<(usize, i32, i32)>,
    widget_paths: Vec<std::path::PathBuf>,
    alpha: f32,
    hit_rects: Vec<crate::styles::HitRect>,
    hit_design_w: f32,
}

static STATE: Mutex<WinState> = Mutex::new(WinState {
    msg_hwnd: 0,
    main_hwnd: 0,
    tray_enabled: false,
    tray_added: false,
    icon: 0,
    icon_big: 0,
    taskbar_created: 0,
    settings: None,
    pinned: false,
    subclassed: 0,
    pending: None,
    pending_drag: None,
    widget_paths: Vec::new(),
    alpha: 1.0,
    hit_rects: Vec::new(),
    hit_design_w: 0.0,
});

fn lock() -> std::sync::MutexGuard<'static, WinState> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn hwnd_of(window: &Window) -> Option<HWND> {
    let handle = <Window as HasWindowHandle>::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as HWND),
        _ => None,
    }
}

/// 從 ICO 容器挑選最接近目標尺寸的圖示資源（純函式邏輯見 platform 測試）。
/// `big` 為 ICON_BIG（SM_CXICON，Alt-Tab/工作列大圖示），否則
/// ICON_SMALL（SM_CXSMICON，標題列/系統匣）。HICON 快取於 STATE
/// 不釋放（程序生命週期內共用）。
fn app_icon(big: bool) -> HICON {
    let existing = if big { lock().icon_big } else { lock().icon };
    if existing != 0 {
        return existing as HICON;
    }
    const ICO: &[u8] = include_bytes!("../../../../assets/icons/clock_icon.ico");
    let size = unsafe { GetSystemMetrics(if big { 11 } else { 49 }) }; // SM_CXICON / SM_CXSMICON
    let target = if size > 0 { size as u32 } else { 32 };
    let Some((offset, len)) = super::ico_best_entry(ICO, target) else {
        return std::ptr::null_mut();
    };
    // SAFETY: offset/len 經 ico_best_entry 驗證在 ICO 範圍內。
    let icon = unsafe {
        CreateIconFromResourceEx(
            ICO.as_ptr().add(offset),
            len as u32,
            1,
            0x0003_0000,
            target as i32,
            target as i32,
            0,
        )
    };
    if !icon.is_null() {
        if big {
            lock().icon_big = icon as usize;
        } else {
            lock().icon = icon as usize;
        }
    }
    icon
}

fn tray_icon() -> HICON {
    app_icon(false)
}

/// 設定視窗圖示（工作列按鈕、Alt-Tab、標題列）：GPUI 視窗類別
/// 未帶 app icon，未設定時工作列顯示通用圖示（使用者 2026-12-19
/// 回報）。exe 本身的檔案圖示由 build.rs 嵌入的 icon 資源提供。
pub fn set_window_icon(window: &Window) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    const WM_SETICON: u32 = 0x0080;
    // SAFETY: hwnd 為有效 GPUI 視窗；HICON 由 app_icon 快取持有。
    unsafe {
        SendMessageW(hwnd, WM_SETICON, 0, app_icon(false) as LPARAM); // ICON_SMALL
        SendMessageW(hwnd, WM_SETICON, 1, app_icon(true) as LPARAM); // ICON_BIG
    }
}

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hwnd = hwnd;
    data.id = 1;
    data.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.callback_message = WM_TRAY_CALLBACK;
    data.icon = tray_icon();
    let tip = wide("HTC Home Clock");
    data.tip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
    data.timeout_or_version = NOTIFYICON_VERSION_4;
    data
}

fn tray_add(hwnd: HWND) -> bool {
    let mut data = notify_data(hwnd);
    // SAFETY: data 已完整初始化，hwnd 為訊息視窗。
    unsafe { Shell_NotifyIconW(NIM_ADD, &mut data) != 0 }
}

fn tray_delete(hwnd: HWND) {
    let mut data = notify_data(hwnd);
    data.flags = 0;
    // SAFETY: 同上。
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &mut data);
    }
}

/// 確保訊息視窗存在（top-level 隱藏視窗，才能收到 TaskbarCreated 廣播）。
fn ensure_msg_window() -> HWND {
    let existing = lock().msg_hwnd;
    if existing != 0 && unsafe { IsWindow(existing as HWND) } != 0 {
        return existing as HWND;
    }
    let class_name = wide("HTC_HOME_CLOCK_MSG");
    // SAFETY: 主執行緒 Win32 呼叫；class 已註冊時 RegisterClassExW 回 0 忽略。
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSEXW {
            cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            wnd_proc: Some(msg_wnd_proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: std::ptr::null_mut(),
            background: std::ptr::null_mut(),
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
            icon_small: std::ptr::null_mut(),
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW as u32,
            class_name.as_ptr(),
            wide("HTC Home Clock").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        if !hwnd.is_null() {
            let mut state = lock();
            state.msg_hwnd = hwnd as usize;
            if state.taskbar_created == 0 {
                state.taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            }
        }
        hwnd
    }
}

pub fn sync_status_item(enabled: bool) {
    let hwnd = ensure_msg_window();
    if hwnd.is_null() {
        return;
    }
    let mut state = lock();
    state.tray_enabled = enabled;
    if enabled && !state.tray_added {
        drop(state);
        if tray_add(hwnd) {
            lock().tray_added = true;
        }
    } else if !enabled && state.tray_added {
        state.tray_added = false;
        drop(state);
        tray_delete(hwnd);
    }
}

pub fn update_menu_settings(settings: &ClockSettings) {
    lock().settings = Some(settings.clone());
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _ref_data: usize,
) -> LRESULT {
    // 滑鼠互動範圍限底版+預報列：透明空白處回
    // HTTRANSPARENT，點擊穿透到桌面圖示/下層視窗。
    // lparam 為螢幕座標；以視窗實際寬/設計寬換算
    // （含 Widget Size 與 DPI），與 macOS 輪詢同一矩形表。
    if msg == WM_NCHITTEST {
        let (rects, design_w) = {
            let state = lock();
            (state.hit_rects.clone(), state.hit_design_w)
        };
        if !rects.is_empty() && design_w > 0.0 {
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: hwnd 為主視窗，rect 為有效輸出指標。
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                let screen_x = (lparam & 0xFFFF) as i16 as i32;
                let screen_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let scale = (rect.right - rect.left) as f32 / design_w;
                if scale > 0.0 {
                    let local_x = (screen_x - rect.left) as f32 / scale;
                    let local_y = (screen_y - rect.top) as f32 / scale;
                    if !crate::styles::point_in_hit_rects(&rects, local_x, local_y) {
                        return HTTRANSPARENT;
                    }
                }
            }
        }
    }
    // Pin 時攔截標題列拖曳與系統選單移動/縮放（原版僅禁止拖曳）。
    if lock().pinned {
        if msg == WM_NCLBUTTONDOWN && wparam == HTCAPTION {
            return 0;
        }
        if msg == WM_SYSCOMMAND && (wparam & 0xFFF0) == SC_MOVE {
            return 0;
        }
        if msg == WM_SYSCOMMAND && (wparam & 0xFFF0) == SC_SIZE {
            return 0;
        }
    }
    // HyperGlass overlay 跟隨主視窗移動/層級/顯示變化（拖曳
    // 迴圈的 SetWindowPos 亦經此同步，overlay 不落後）。
    if matches!(msg, 0x0047 | 0x0018) {
        // WM_WINDOWPOSCHANGED / WM_SHOWWINDOW
        hyper_follow(hwnd);
    }
    // SAFETY: subclass 鏈的標準轉交。
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

pub fn apply_main_window_behavior(
    window: &Window,
    settings: &ClockSettings,
    hovered: bool,
    apply_alpha: bool,
) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    set_window_icon(window);
    {
        let mut state = lock();
        state.main_hwnd = hwnd as usize;
        state.settings = Some(settings.clone());
        state.pinned = settings.common.pin;
        let (rects, (design_w, _)) = super::hit_rects_for(settings);
        state.hit_rects = rects;
        state.hit_design_w = design_w;
        if state.subclassed != hwnd as usize {
            state.subclassed = hwnd as usize;
            drop(state);
            // SAFETY: hwnd 為 GPUI 主視窗；subclass proc 為靜態函式。
            unsafe { SetWindowSubclass(hwnd, subclass_proc, 1, 0) };
        }
    }
    // SAFETY: hwnd 為有效 GPUI 視窗，主執行緒呼叫。
    unsafe {
        // 置頂 / 取消置頂（Pin 不加桌面層級，原版僅防拖曳）。
        SetWindowPos(
            hwnd,
            if settings.common.top_most {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        // 工作列按鈕與 layered alpha 的 exstyle。
        let mut exstyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        exstyle |= WS_EX_LAYERED;
        if settings.common.use_tray_icon {
            exstyle |= WS_EX_TOOLWINDOW;
            exstyle &= !WS_EX_APPWINDOW;
        } else {
            exstyle &= !WS_EX_TOOLWINDOW;
            exstyle |= WS_EX_APPWINDOW;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, exstyle);
        // 無邊框（對齊 macOS）：GPUI 預設 WS_SYSMENU 會讓 DWM
        // 畫出邊框與關閉鈕；移除 caption/sysmenu/thickframe 改
        // WS_POPUP，並關 DWM 邊框色與圓角。設定頁視窗不經此路徑，
        // 保留正常外框。拖曳走手動拖曳迴圈，不受影響。
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let borderless = (style
            & !(WS_CAPTION
                | WS_SYSMENU
                | WS_THICKFRAME
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_BORDER
                | WS_DLGFRAME))
            | WS_POPUP as isize;
        if borderless != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, borderless);
        }
        let corner = DWMWCP_DONOTROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const u32 as *const c_void,
            4,
        );
        let border_color = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_color as *const u32 as *const c_void,
            4,
        );
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let alpha = if apply_alpha {
            effective_opacity(settings, hovered)
        } else {
            1.0
        };
        SetLayeredWindowAttributes(hwnd, 0, (alpha * 255.0).round() as u8, LWA_ALPHA);
        lock().alpha = alpha as f32;
        hyper_apply_alpha(alpha as f32);
    }
}

fn append(menu: HMENU, flags: u32, id: usize, text: &str) {
    // SAFETY: menu 為 CreatePopupMenu 建立的選單。
    unsafe { AppendMenuW(menu, flags, id, wide(text).as_ptr()) };
}

fn append_checked(menu: HMENU, id: usize, text: &str, checked: bool, enabled: bool) {
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }
    if !enabled {
        flags |= MF_GRAYED;
    }
    append(menu, flags, id, text);
}

fn separator(menu: HMENU) {
    // SAFETY: 同上。
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) };
}

/// 建立選單。tray=true 時含樣式子選單、Widget 子選單與 About
/// （對齊 menu bar 命令集）；右鍵選單對齊 macOS NSMenu 項目。
fn build_menu(settings: &ClockSettings, tray: bool) -> HMENU {
    let lang = &settings.common.language;
    let tr = htchome_ui::settings_ui::tr;
    // SAFETY: 主執行緒建立選單；子選單以 MF_POPUP 掛入，DestroyMenu 連帶釋放。
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return menu;
        }
        if style_has_weather(settings.style) {
            let demo = CreatePopupMenu();
            for (index, kind) in DemoKind::ALL.iter().enumerate() {
                append(
                    demo,
                    MF_STRING,
                    ID_DEMO_BASE + index,
                    match kind {
                        DemoKind::Clouds => tr(lang, "Clouds", "雲"),
                        DemoKind::Lightning => tr(lang, "Lightning", "閃電"),
                        DemoKind::Snow => tr(lang, "Snow", "雪"),
                        DemoKind::Rain => tr(lang, "Rain", "雨"),
                    },
                );
            }
            append(menu, MF_POPUP, demo as usize, tr(lang, "Demo", "示範"));
            append(menu, MF_STRING, ID_REFRESH, tr(lang, "Refresh", "重新整理"));
            let has_location = settings
                .location_code
                .as_deref()
                .is_some_and(|code| !code.is_empty());
            append_checked(
                menu,
                ID_FORECAST,
                tr(lang, "Show forecast bar", "顯示預報列"),
                settings.show_forecast,
                has_location,
            );
            separator(menu);
        }
        if tray {
            let styles = CreatePopupMenu();
            for (index, style) in ALL_STYLES.iter().enumerate() {
                append_checked(
                    styles,
                    ID_STYLE_BASE + index,
                    style_label(*style),
                    settings.style == *style,
                    true,
                );
            }
            append(menu, MF_POPUP, styles as usize, tr(lang, "Style", "樣式"));
            separator(menu);
        }
        append_checked(
            menu,
            ID_PIN,
            tr(lang, "Pin", "釘選"),
            settings.common.pin,
            true,
        );
        append_checked(
            menu,
            ID_TOPMOST,
            tr(lang, "Show on top of all windows", "顯示在所有視窗最上層"),
            settings.common.top_most,
            true,
        );
        separator(menu);
        append(menu, MF_STRING, ID_OPTIONS, tr(lang, "Options…", "設定⋯"));
        if tray {
            append(menu, MF_STRING, ID_ABOUT, tr(lang, "About…", "關於⋯"));
            let widgets = find_sibling_widgets();
            {
                let mut state = lock();
                state.widget_paths = widgets.iter().map(|(_, p)| p.clone()).collect();
            }
            let submenu = CreatePopupMenu();
            if widgets.is_empty() {
                append(
                    submenu,
                    MF_STRING | MF_GRAYED,
                    0,
                    tr(
                        lang,
                        "(no other widgets installed)",
                        "（未安裝其他 widget）",
                    ),
                );
            } else {
                for (index, (label, _)) in widgets.iter().enumerate() {
                    append(submenu, MF_STRING, ID_WIDGET_BASE + index, label);
                }
            }
            append(menu, MF_POPUP, submenu as usize, "Widget");
        }
        append(menu, MF_STRING, ID_CLOSE, tr(lang, "Close", "關閉"));
        menu
    }
}

fn dispatch_menu_id(id: usize) {
    match id {
        0 => {}
        ID_REFRESH => push_context_command(ContextMenuCommand::Refresh),
        ID_FORECAST => push_context_command(ContextMenuCommand::ToggleForecast),
        ID_PIN => push_context_command(ContextMenuCommand::TogglePin),
        ID_TOPMOST => push_context_command(ContextMenuCommand::ToggleTopMost),
        ID_OPTIONS => push_context_command(ContextMenuCommand::OpenOptions),
        ID_ABOUT => push_context_command(ContextMenuCommand::OpenAbout),
        ID_CLOSE => push_context_command(ContextMenuCommand::Close),
        id if (ID_DEMO_BASE..ID_DEMO_BASE + DemoKind::ALL.len()).contains(&id) => {
            push_context_command(ContextMenuCommand::Demo(DemoKind::ALL[id - ID_DEMO_BASE]));
        }
        id if (ID_STYLE_BASE..ID_STYLE_BASE + ALL_STYLES.len()).contains(&id) => {
            push_context_command(ContextMenuCommand::SwitchStyle(
                ALL_STYLES[id - ID_STYLE_BASE],
            ));
        }
        id if id >= ID_WIDGET_BASE => {
            let path = lock().widget_paths.get(id - ID_WIDGET_BASE).cloned();
            if let Some(path) = path {
                push_tray_command(TrayCommand::LaunchWidget(path));
            }
        }
        _ => {}
    }
}

fn pop_menu_now(owner: HWND, settings: &ClockSettings, point: POINT, tray: bool) {
    if super::menu_is_tracking() {
        return;
    }
    let menu = build_menu(settings, tray);
    if menu.is_null() {
        return;
    }
    super::MENU_TRACKING.store(true, super::Ordering::SeqCst);
    // SAFETY: owner 為主視窗或訊息視窗；TrackPopupMenuEx 巢狀訊息迴圈
    // 期間命令 poll 以 MENU_TRACKING 暫停，timer 更新 entity 不重入借用
    // （彈出已延後至離開 GPUI 事件處理）。
    let chosen = unsafe {
        SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | if tray { TPM_BOTTOMALIGN } else { 0 };
        let chosen = TrackPopupMenuEx(menu, flags, point.x, point.y, owner, std::ptr::null_mut());
        PostMessageW(owner, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    super::MENU_TRACKING.store(false, super::Ordering::SeqCst);
    if chosen > 0 {
        dispatch_menu_id(chosen as usize);
    }
}

/// 開始拖曳主視窗：GPUI Windows 未實作 start_window_move（預設 no-op），
/// 以 PostMessage 延後執行手動拖曳迴圈（見 drag_window_now），
/// 離開 GPUI 事件處理避免巢狀迴圈重入。Pin 時呼叫端已把關，
/// subclass 另攔截系統移動訊息做第二層防護。
pub fn start_window_move(window: &Window) {
    if std::env::var_os("HTCHOME_DEBUG_TRAY").is_some() {
        let _ = std::fs::write(
            std::env::temp_dir().join("htchome-drag-debug.log"),
            format!("start_window_move pinned={}\n", lock().pinned),
        );
    }
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    if lock().pinned {
        return;
    }
    let mut point = POINT { x: 0, y: 0 };
    let mut rect = RECT::default();
    // SAFETY: hwnd 有效；記錄游標與視窗左上角偏移供拖曳迴圈使用。
    unsafe {
        GetCursorPos(&mut point);
        GetWindowRect(hwnd, &mut rect);
    }
    let msg_hwnd = ensure_msg_window();
    if msg_hwnd.is_null() {
        return;
    }
    lock().pending_drag = Some((hwnd as usize, point.x - rect.left, point.y - rect.top));
    // 延後到訊息迴圈下一輪執行拖曳，離開 GPUI 事件處理。
    // SAFETY: msg_hwnd 為我們建立的訊息視窗。
    unsafe { PostMessageW(msg_hwnd, WM_DRAG_WINDOW, 0, 0) };
}

/// 手動拖曳迴圈：GPUI wndproc 不處理 WM_NCLBUTTONDOWN(HTCAPTION)
/// 的 DefWindowProc 移動，故以 GetAsyncKeyState 輪詢左鍵狀態、
/// SetWindowPos 跟隨游標（原生拖曳同樣為 modal 迴圈，timer 暫停可接受）。
fn drag_window_now(hwnd: HWND, offset_x: i32, offset_y: i32) {
    // SAFETY: hwnd 為主視窗；左鍵放開即結束。
    unsafe {
        while GetAsyncKeyState(0x01) as u16 & 0x8000 != 0 {
            if lock().pinned {
                break;
            }
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                point.x - offset_x,
                point.y - offset_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | 0x0004, // SWP_NOZORDER
            );
            Sleep(8);
        }
    }
}

pub fn pop_up_context_menu(
    window: &Window,
    settings: &ClockSettings,
    position: gpui::Point<gpui::Pixels>,
) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    if super::menu_is_tracking() {
        return;
    }
    // GPUI 座標為邏輯點；以視窗 scale factor 換算實體像素再轉螢幕座標。
    let scale = window.scale_factor();
    let mut point = POINT {
        x: (position.x.as_f32() * scale).round() as i32,
        y: (position.y.as_f32() * scale).round() as i32,
    };
    // SAFETY: hwnd 有效，point 為 client 座標。
    unsafe { ClientToScreen(hwnd, &mut point) };
    let msg_hwnd = ensure_msg_window();
    if msg_hwnd.is_null() {
        pop_menu_now(hwnd, settings, point, false);
        return;
    }
    {
        let mut state = lock();
        if state.pending.is_some() {
            return;
        }
        state.pending = Some(PendingMenu {
            owner: hwnd as usize,
            settings: settings.clone(),
            point,
            tray: false,
        });
    }
    // 延後到訊息迴圈下一輪彈出，離開 GPUI 事件處理（entity 借用）。
    // SAFETY: msg_hwnd 為我們建立的訊息視窗。
    if unsafe { PostMessageW(msg_hwnd, WM_POP_PENDING_MENU, 0, 0) } == 0 {
        let pending = lock().pending.take();
        if let Some(pending) = pending {
            pop_menu_now(
                pending.owner as HWND,
                &pending.settings,
                pending.point,
                pending.tray,
            );
        }
    }
}

fn focus_main_window() {
    let hwnd = lock().main_hwnd as HWND;
    if !hwnd.is_null() && unsafe { IsWindow(hwnd) } != 0 {
        // SAFETY: hwnd 為主視窗。
        unsafe {
            ShowWindow(hwnd, 5); // SW_SHOW
            SetForegroundWindow(hwnd);
        }
    }
}

unsafe extern "system" fn msg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = lock().taskbar_created;
    if taskbar_created != 0 && msg == taskbar_created {
        // Explorer 重啟：系統匣圖示需重建。
        let enabled = lock().tray_enabled;
        if enabled {
            lock().tray_added = false;
            if tray_add(hwnd) {
                lock().tray_added = true;
            }
        }
        return 0;
    }
    match msg {
        WM_TRAY_CALLBACK => {
            // NOTIFYICON_VERSION_4：lParam 低字為事件訊息。
            let event = (lparam & 0xFFFF) as u32;
            if std::env::var_os("HTCHOME_DEBUG_TRAY").is_some() {
                let _ = std::fs::write(
                    std::env::temp_dir().join("htchome-tray-debug.log"),
                    format!("tray callback event=0x{event:X} wparam={wparam} lparam={lparam}\n"),
                );
            }
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => focus_main_window(),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    let settings = lock().settings.clone().unwrap_or_default();
                    let mut point = POINT { x: 0, y: 0 };
                    // SAFETY: 取得游標螢幕座標。
                    unsafe { GetCursorPos(&mut point) };
                    pop_menu_now(hwnd, &settings, point, true);
                }
                _ => {}
            }
            0
        }
        WM_POP_PENDING_MENU => {
            let pending = lock().pending.take();
            if let Some(pending) = pending {
                pop_menu_now(
                    pending.owner as HWND,
                    &pending.settings,
                    pending.point,
                    pending.tray,
                );
            }
            0
        }
        WM_DRAG_WINDOW => {
            let pending = lock().pending_drag.take();
            if let Some((hwnd, offset_x, offset_y)) = pending {
                drag_window_now(hwnd as HWND, offset_x, offset_y);
            }
            0
        }
        WM_DESTROY => {
            let added = lock().tray_added;
            if added {
                tray_delete(hwnd);
                lock().tray_added = false;
            }
            0
        }
        // SAFETY: 預設處理。
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// 結束時移除系統匣圖示（程序結束 Explorer 亦會清理，此為即時移除）。
pub fn remove_tray_icon() {
    let (hwnd, added) = {
        let state = lock();
        (state.msg_hwnd as HWND, state.tray_added)
    };
    if added && !hwnd.is_null() {
        tray_delete(hwnd);
        lock().tray_added = false;
    }
    let icon = lock().icon;
    if icon != 0 {
        // SAFETY: icon 為 tray_icon 建立並保存的 HICON。
        unsafe { DestroyIcon(icon as HICON) };
        lock().icon = 0;
    }
}

// ---------------------------------------------------------------------------
// HyperGlass 真玻璃底版（rf-glass，MIT，見根目錄 NOTICE.md）
// ---------------------------------------------------------------------------
//
// rf-glass 以螢幕擷取 + DirectComposition 繪製形狀化玻璃（折射/
// 霜化桌面背景）。它為 attach 的 HWND 建立自己的 composition
// target，而 GPUI Windows 視窗已有 composition target，直接
// attach 會得到 DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED
// （VM 實測）。故建立與主視窗同位置/同尺寸、緊貼其下的
// 透明 click-through overlay 視窗 attach rf-glass，GPUI 透明
// 底版讓玻璃透出。主面板與預報列各一張 overlay、各一個
// shape 且參數完全相同（dark/tint/frost/shadow 同路徑）。
// 前版預報列用 rf-glass lens（選取膠囊設計：亮度 x1.08 +
// 白色 tint alpha 0.10，主面板 shape 則深色 tint），深色
// 背景下預報列明顯較亮（使用者 2026-12-21 截圖量測：背景
// 約 24、主面板約 20、預報列約 32-37），故改雙 overlay
// 統一亮度。座標皆為 device px、client 左上原點，
// GPUI point 座標乘 window.scale_factor() 換算；overlay 與主
// 視窗 client 區重合，座標系一致。
//
// 狀態機：sync 在 render 內、底版 element 建立之前呼叫，attach
// 當幀即更新 HYPER_ACTIVE，styles 同幀讀取決定自繪與否，不雙層
// 也不閃爍常駐。引擎非同步轉 Failed/Off 時 watcher 執行緒更新
// 快取並 InvalidateRect 請求重繪，下一幀 sync 做 detach 與退避
// 重試；曾失敗後的重試在 Running 前維持自繪 fallback，避免
// Starting 期間底版閃爍。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 目前真玻璃是否應取代自繪底版（attach 成功且 Starting/Running）。
static HYPER_ACTIVE: AtomicBool = AtomicBool::new(false);

/// attach/引擎失敗後的重試間隔，避免每幀重啟擷取 session。
const HYPER_RETRY_AFTER: Duration = Duration::from_secs(5);

const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const WS_EX_TOPMOST: isize = 0x0000_0008;
const SWP_SHOWWINDOW: u32 = 0x0040;
const SWP_HIDEWINDOW: u32 = 0x0080;

#[derive(Default)]
struct HyperState {
    /// GPUI 主視窗 HWND（isize）；0 = 未 attach。
    clock: isize,
    /// 承載 rf-glass 的 overlay HWND：[0] 主面板、[1] 預報列；
    /// 0 = 未建立（預報收合時 [1] 銷毀）。
    overlays: [isize; 2],
    /// 已送出的 shape（device px 量化鍵），避免每幀重送。
    options_keys: [Option<(i32, i32, i32, i32, i32)>; 2],
    /// overlay 已套用的位置/尺寸/可見/置頂鍵，避免每幀 SetWindowPos。
    follow_key: Option<(i32, i32, i32, i32, bool, bool)>,
    /// 最近一次失敗時刻（退避重試）。
    failed_at: Option<Instant>,
    /// 本輪 Hyper 樣式期間是否曾失敗（重試時 Starting 不抑制自繪）。
    ever_failed: bool,
    /// attach 世代：watcher 以此判斷自己是否已被取代。
    generation: u64,
    /// debug log 是否已記錄 Running（避免每幀刷 log）。
    logged_running: bool,
    /// 已送出的 GlassEffects.opacity（千分比量化鍵）。
    effects_opacity_key: Option<i32>,
}

static HYPER: Mutex<HyperState> = Mutex::new(HyperState {
    clock: 0,
    overlays: [0, 0],
    options_keys: [None, None],
    follow_key: None,
    failed_at: None,
    ever_failed: false,
    generation: 0,
    logged_running: false,
    effects_opacity_key: None,
});

fn hyper_lock() -> std::sync::MutexGuard<'static, HyperState> {
    HYPER.lock().unwrap_or_else(|e| e.into_inner())
}

fn hyper_debug() -> bool {
    std::env::var_os("HTCHOME_HYPER_DEBUG").is_some()
}

/// 真玻璃是否作用中（供 styles 決定底版自繪與否）。
pub fn hyper_glass_active() -> bool {
    HYPER_ACTIVE.load(Ordering::Relaxed)
}

fn quantize(rect: (f32, f32, f32, f32, f32)) -> (i32, i32, i32, i32, i32) {
    (
        rect.0.round() as i32,
        rect.1.round() as i32,
        rect.2.round() as i32,
        rect.3.round() as i32,
        rect.4.round() as i32,
    )
}

fn glass_options(rect: (f32, f32, f32, f32, f32), scale_factor: f32) -> rf_glass::GlassOptions {
    rf_glass::GlassOptions {
        // Sense4 面板為深色底版，玻璃取深色調。
        dark: true,
        radius_px: Some(rect.4),
        cut_corners: true,
        shape: Some([rect.0, rect.1, rect.2, rect.3]),
        // 對齊自繪 panel_shadow：dy 1pt、blur 2pt、alpha 0x80；
        // 小範圍陰影，不做大面積擴散。
        shadow: Some(rf_glass::Shadow {
            opacity: 0.5,
            dy: scale_factor,
            blur: 2.0 * scale_factor,
        }),
    }
}

unsafe extern "system" fn hyper_overlay_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: overlay 不處理任何訊息，全部預設處理。
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// 建立透明 click-through overlay（與主視窗 client 區重合）。
fn create_hyper_overlay() -> isize {
    let class_name = wide("HtcHomeHyperGlassOverlay");
    let class = WNDCLASSEXW {
        cb_size: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        wnd_proc: Some(hyper_overlay_proc),
        cls_extra: 0,
        wnd_extra: 0,
        // SAFETY: null = 目前程序模組。
        instance: unsafe { GetModuleHandleW(std::ptr::null()) },
        icon: std::ptr::null_mut(),
        cursor: std::ptr::null_mut(),
        background: std::ptr::null_mut(),
        menu_name: std::ptr::null(),
        class_name: class_name.as_ptr(),
        icon_small: std::ptr::null_mut(),
    };
    // SAFETY: class 結構在呼叫期間有效；重複註冊回傳 0 忽略。
    unsafe { RegisterClassExW(&class) };
    // SAFETY: class 已註冊；WS_POPUP 無邊框，exstyle 使其
    // click-through、不搶焦點、不進工作列。不可加
    // WS_EX_LAYERED：layered 視窗的 DirectComposition per-pixel
    // alpha 被忽略，shape 外呈不透明黑色大框（VM 實測，移除
    // 後 shape 外完全透明）；視窗 alpha 改以 rf-glass
    // GlassEffects.opacity 同步（見 hyper_apply_effects_opacity）。
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW as u32,
            class_name.as_ptr(),
            wide("").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    };
    hwnd as isize
}

/// overlay 跟隨主視窗：位置/尺寸對齊 client 區、z-order 緊貼
/// 主視窗之下、置頂與可見狀態鏡射。呼叫端須持有 HYPER 鎖。
fn hyper_follow_locked(state: &mut HyperState) {
    if state.clock == 0 || state.overlays.iter().all(|&o| o == 0) {
        return;
    }
    let clock = state.clock as HWND;
    let mut client = RECT::default();
    let mut origin = POINT { x: 0, y: 0 };
    // SAFETY: clock/overlay 為有效視窗，主執行緒呼叫。
    let (visible, topmost) = unsafe {
        GetClientRect(clock, &mut client);
        ClientToScreen(clock, &mut origin);
        (
            IsWindowVisible(clock) != 0,
            GetWindowLongPtrW(clock, GWL_EXSTYLE) & WS_EX_TOPMOST != 0,
        )
    };
    let key = (
        origin.x,
        origin.y,
        client.right - client.left,
        client.bottom - client.top,
        visible,
        topmost,
    );
    if state.follow_key == Some(key) {
        return;
    }
    state.follow_key = Some(key);
    // SAFETY: 同上；先鏡射置頂帶，再以 insertAfter=clock 把
    // overlay 放到主視窗正下方。逆序處理使最終 z-order 為
    // clock -> 主面板 overlay -> 預報 overlay，與
    // hyper_assert_zorder_locked 的期望鏈一致不互相打架。
    for overlay in state.overlays.iter().rev().copied().filter(|&o| o != 0) {
        let overlay = overlay as HWND;
        unsafe {
            let overlay_topmost = GetWindowLongPtrW(overlay, GWL_EXSTYLE) & WS_EX_TOPMOST != 0;
            if overlay_topmost != topmost {
                SetWindowPos(
                    overlay,
                    if topmost {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            SetWindowPos(
                overlay,
                clock,
                key.0,
                key.1,
                key.2,
                key.3,
                SWP_NOACTIVATE
                    | if visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_HIDEWINDOW
                    },
            );
        }
    }
}

/// subclass 回呼用：主視窗移動/層級/顯示變化時同步 overlay。
fn hyper_follow(clock: HWND) {
    let mut state = hyper_lock();
    if state.clock == clock as isize {
        // 位置已變，強制重新套用（follow_key 比對仍會擋下未變者，
        // 但 z-order 變化不反映在 key 內，故先清除）。
        state.follow_key = None;
        hyper_follow_locked(&mut state);
    }
}

/// 確保 overlay 緊貼主視窗正下方。其他視窗（設定視窗等）開啟/
/// 浮起時會插到主視窗與 overlay 之間：主視窗透明底版透出的是
/// 該視窗的深色背景、玻璃被壓在其下，主底版看似黑色無效果
/// （預報列未被重疊時仍有折射）。sync 與 watcher 定期檢查
/// z-order，不符才 SetWindowPos 修正，不干擾其他視窗層級
/// （overlay 永遠在主視窗之下）。呼叫端須持有 HYPER 鎖。
fn hyper_assert_zorder_locked(state: &HyperState) {
    if state.clock == 0 || state.overlays.iter().all(|&o| o == 0) {
        return;
    }
    const GW_HWNDNEXT: u32 = 2;
    // 期望鏈：clock -> 主面板 overlay -> 預報 overlay，
    // 逐段檢查、只修正不符段。
    let mut above = state.clock;
    for overlay in state.overlays.iter().copied().filter(|&o| o != 0) {
        // SAFETY: clock/overlay 為有效視窗。
        unsafe {
            if GetWindow(above as HWND, GW_HWNDNEXT) != overlay as HWND {
                SetWindowPos(
                    overlay as HWND,
                    above as HWND,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                if hyper_debug() {
                    eprintln!("[hyper] z-order re-asserted below clock");
                }
            }
        }
        above = overlay;
    }
}

/// 玻璃整體不透明度 = 視窗 layered alpha（opacity 設定/hover）
/// × HyperGlass 效果不透明度滑桿（platform 全域百分比），以
/// rf-glass GlassEffects.opacity 套用（overall opacity
/// multiplier；LookParams.tint 是主題色調濃度，非不透明度，
/// 故不用）。呼叫端須持有 HYPER 鎖。
fn hyper_apply_effects_opacity_locked(state: &mut HyperState, alpha: f32) {
    if state.overlays.iter().all(|&o| o == 0) {
        return;
    }
    let percent = super::hyperglass_effect_opacity_percent();
    let opacity = (alpha * percent as f32 / 100.0).clamp(0.0, 1.0);
    let key = (opacity * 1000.0).round() as i32;
    if state.effects_opacity_key == Some(key) {
        return;
    }
    state.effects_opacity_key = Some(key);
    for overlay in state.overlays.iter().copied().filter(|&o| o != 0) {
        rf_glass::set_effects(
            overlay,
            rf_glass::GlassEffects {
                opacity,
                ..Default::default()
            },
        );
    }
    if hyper_debug() {
        eprintln!("[hyper] effects opacity={opacity:.3} alpha={alpha} percent={percent}");
    }
}

/// 主視窗 layered alpha 變化（hover/opacity 設定）時同步玻璃。
fn hyper_apply_alpha(alpha: f32) {
    let mut state = hyper_lock();
    hyper_apply_effects_opacity_locked(&mut state, alpha);
}

/// watcher：引擎狀態非同步變化（Starting→Running/Failed）時更新
/// HYPER_ACTIVE 並請求重繪，讓底版在真玻璃與自繪 fallback 間
/// 即時切換，不必等下一次排程 render。overlay 集合每輪自
/// state 讀取（預報 overlay 後建立/銷毀都跟得上）；detach 或
/// 新 attach 後世代不符即退出。
fn spawn_hyper_watcher(clock: isize, generation: u64) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let (overlays, ever_failed) = {
                let state = hyper_lock();
                if state.clock != clock || state.generation != generation {
                    return;
                }
                (state.overlays, state.ever_failed)
            };
            hyper_assert_zorder_locked(&hyper_lock());
            let active = hyper_engine_active(&overlays, ever_failed);
            if HYPER_ACTIVE.swap(active, Ordering::Relaxed) != active {
                if hyper_debug() {
                    eprintln!("[hyper] watcher active={active} overlays={overlays:?}");
                }
                // SAFETY: clock 為 GPUI 主視窗；rect null = 整窗失效。
                unsafe { InvalidateRect(clock as HWND, std::ptr::null(), 0) };
            }
        }
    });
}

/// 雙 overlay 引擎彙總：任一 Failed/Off = 不作用（sync 下一幀
/// detach 退避）；全部 Running = 作用；其餘 Starting 期間僅
/// 首次（未曾失敗）抑制自繪。
fn hyper_engine_active(overlays: &[isize; 2], ever_failed: bool) -> bool {
    let mut any = false;
    let mut all_running = true;
    for overlay in overlays.iter().copied().filter(|&o| o != 0) {
        any = true;
        match rf_glass::state(overlay) {
            rf_glass::GlassState::Running => {}
            rf_glass::GlassState::Starting => all_running = false,
            rf_glass::GlassState::Failed(_) | rf_glass::GlassState::Off => return false,
        }
    }
    any && (all_running || !ever_failed)
}

fn detach_overlay(overlay: isize) {
    if overlay == 0 {
        return;
    }
    rf_glass::detach(overlay);
    // SAFETY: overlay 為我們建立的視窗，主執行緒銷毀。
    unsafe { DestroyWindow(overlay as HWND) };
    if hyper_debug() {
        eprintln!("[hyper] detach overlay={overlay:#x}");
    }
}

fn detach_hyper_locked(state: &mut HyperState) {
    if state.clock != 0 {
        rf_glass::exclude_from_capture(state.clock, false);
    }
    for overlay in state.overlays {
        detach_overlay(overlay);
    }
    state.clock = 0;
    state.overlays = [0, 0];
    state.options_keys = [None, None];
    state.follow_key = None;
    state.logged_running = false;
    state.effects_opacity_key = None;
    state.generation += 1;
    HYPER_ACTIVE.store(false, Ordering::Relaxed);
}

/// 同步 HyperGlass 矩形（GPUI point 座標，第一個主面板、第二個
/// 預報列）；空陣列 detach（切換非 Hyper 樣式時無殘留）。
/// 主面板與預報列各一張 overlay shape、參數相同，亮度一致
/// （不用 lens，見檔頭說明）；預報收合時銷毀預報 overlay。
pub fn sync_hyper_glass(window: &Window, rects: &[(f32, f32, f32, f32, f32)]) {
    let Some(clock_hwnd) = hwnd_of(window) else {
        return;
    };
    let clock = clock_hwnd as isize;
    // 先讀 alpha 再取 HYPER 鎖，避免與 apply 路徑鎖序反轉。
    let alpha = lock().alpha;
    let mut state = hyper_lock();

    if rects.is_empty() {
        if state.overlays.iter().any(|&o| o != 0) {
            detach_hyper_locked(&mut state);
        }
        state.failed_at = None;
        state.ever_failed = false;
        return;
    }

    // 主視窗換了（理論上不換，防呆）：先 detach 舊的。
    if state.clock != 0 && state.clock != clock {
        detach_hyper_locked(&mut state);
    }

    // 失敗退避：期間走自繪 fallback，不每幀重啟擷取。
    if state.overlays[0] == 0
        && state
            .failed_at
            .is_some_and(|failed_at| failed_at.elapsed() < HYPER_RETRY_AFTER)
    {
        HYPER_ACTIVE.store(false, Ordering::Relaxed);
        return;
    }

    let sf = window.scale_factor();
    let to_device =
        |r: &(f32, f32, f32, f32, f32)| (r.0 * sf, r.1 * sf, r.2 * sf, r.3 * sf, r.4 * sf);
    let wanted = [Some(to_device(&rects[0])), rects.get(1).map(to_device)];

    for (idx, rect) in wanted.into_iter().enumerate() {
        match rect {
            Some(rect) => {
                if state.overlays[idx] == 0 {
                    let overlay = create_hyper_overlay();
                    if overlay == 0 {
                        detach_hyper_locked(&mut state);
                        state.failed_at = Some(Instant::now());
                        state.ever_failed = true;
                        return;
                    }
                    state.clock = clock;
                    state.overlays[idx] = overlay;
                    // 新 overlay 尚未套用跟隨/效果不透明度，
                    // 清除快取強制下方重送。
                    state.follow_key = None;
                    state.effects_opacity_key = None;
                    hyper_follow_locked(&mut state);
                    if idx == 0 {
                        // 主視窗內容（翻頁卡/文字）不進螢幕擷取，
                        // 避免玻璃折射到自己的內容；detach 時
                        // 解除。Session 擷取模式下截圖仍可見；
                        // Affinity 模式（舊 Windows）視窗會自
                        // 截圖消失，為 rf-glass 擷取方式的已知
                        // 副作用。兩張 overlay 本身由 rf-glass
                        // 引擎自擷取排除清單處理，不互相折射。
                        rf_glass::exclude_from_capture(clock, true);
                    }
                    let ok = rf_glass::attach_with(overlay, glass_options(rect, sf));
                    if hyper_debug() {
                        eprintln!(
                            "[hyper] attach_with[{idx}] ok={ok} clock={clock:#x} \
                             overlay={overlay:#x} sf={sf} rect={rect:?} state={:?} \
                             capture={:?} alpha={alpha}",
                            rf_glass::state(overlay),
                            rf_glass::capture_mode(),
                        );
                    }
                    if !ok {
                        detach_hyper_locked(&mut state);
                        state.failed_at = Some(Instant::now());
                        state.ever_failed = true;
                        return;
                    }
                    state.options_keys[idx] = Some(quantize(rect));
                    if idx == 0 {
                        state.failed_at = None;
                        state.generation += 1;
                        let generation = state.generation;
                        drop(state);
                        spawn_hyper_watcher(clock, generation);
                        state = hyper_lock();
                        if state.overlays[0] != overlay {
                            return;
                        }
                    }
                } else if state.options_keys[idx] != Some(quantize(rect)) {
                    rf_glass::set_options(state.overlays[idx], glass_options(rect, sf));
                    state.options_keys[idx] = Some(quantize(rect));
                    if hyper_debug() {
                        eprintln!("[hyper] set_options[{idx}] rect={rect:?}");
                    }
                }
            }
            None => {
                if state.overlays[idx] != 0 {
                    detach_overlay(state.overlays[idx]);
                    state.overlays[idx] = 0;
                    state.options_keys[idx] = None;
                    if hyper_debug() {
                        eprintln!("[hyper] forecast overlay removed");
                    }
                }
            }
        }
    }

    hyper_follow_locked(&mut state);
    hyper_assert_zorder_locked(&state);

    // 效果不透明度（滑桿/alpha 變更時才實際送出，雙 overlay 同值）。
    hyper_apply_effects_opacity_locked(&mut state, alpha);

    // 本幀底版決策：雙引擎 Running 用真玻璃；Starting 僅首次
    // （未曾失敗）抑制自繪；任一 Failed/Off 立即 fallback
    // 自繪並 detach，退避後重試（擷取環境可能恢復）。
    let failed = state.overlays.iter().copied().filter(|&o| o != 0).any(|o| {
        matches!(
            rf_glass::state(o),
            rf_glass::GlassState::Failed(_) | rf_glass::GlassState::Off
        )
    });
    if failed {
        if hyper_debug() {
            eprintln!("[hyper] engine not running; fallback + detach");
        }
        detach_hyper_locked(&mut state);
        state.failed_at = Some(Instant::now());
        state.ever_failed = true;
        return;
    }
    let active = hyper_engine_active(&state.overlays, state.ever_failed);
    HYPER_ACTIVE.store(active, Ordering::Relaxed);
    if active && hyper_debug() && !state.logged_running {
        state.logged_running = true;
        eprintln!(
            "[hyper] running capture={:?} alpha={alpha}",
            rf_glass::capture_mode()
        );
    }
}
