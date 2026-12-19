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
