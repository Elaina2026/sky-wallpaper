//! Phát hiện khi nào nên Hard Pause: app fullscreen / cửa sổ phóng to / dùng pin.

use rwp_common::{AppSettings, PauseReason};
use std::ffi::c_void;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "SHELLDLL_DefView",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "RwpWallpaperWindow",
];

struct Ctx<'a> {
    settings: &'a AppSettings,
    own_pid: u32,
    primary: HMONITOR,
    primary_rect: RECT,
    found: Option<PauseReason>,
}

fn monitor_rect(mon: HMONITOR) -> Option<RECT> {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(mon, &mut mi).as_bool().then_some(mi.rcMonitor) }
}

fn is_shell_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 96];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) }.max(0) as usize;
    let slice = &buf[..n];
    SHELL_CLASSES.iter().any(|cls| cls.len() == slice.len() && cls.encode_utf16().eq(slice.iter().copied()))
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut v: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut v as *mut u32 as *mut c_void, 4).is_ok() && v != 0
    }
}

fn covers(r: &RECT, m: &RECT) -> bool {
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

/// Cửa sổ `hwnd` có đang che màn hình chính theo cách mà cài đặt yêu cầu dừng không?
fn classify(hwnd: HWND, c: &Ctx) -> Option<PauseReason> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == c.own_pid {
            return None;
        }
        // Lớp phủ trong suốt/không kích hoạt (vd. overlay của card đồ họa) không tính.
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 {
            return None;
        }
        if is_shell_class(hwnd) {
            return None;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if mon != c.primary {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return None;
        }
        let candidate = if c.settings.pause_on_fullscreen && covers(&r, &c.primary_rect) {
            Some(PauseReason::Fullscreen)
        } else if c.settings.pause_on_maximized && IsZoomed(hwnd).as_bool() {
            Some(PauseReason::Maximized)
        } else {
            None
        }?;
        // Chỉ gọi DWM RPC (`DwmGetWindowAttribute`) sau khi các phép kiểm tra cục bộ đã khớp.
        if is_cloaked(hwnd) {
            return None;
        }
        Some(candidate)
    }
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let c = &mut *(lparam.0 as *mut Ctx);
    if let Some(r) = classify(hwnd, c) {
        // Ưu tiên Fullscreen hơn Maximized.
        if c.found != Some(PauseReason::Fullscreen) {
            c.found = Some(r);
        }
        if r == PauseReason::Fullscreen {
            return BOOL(0);
        }
    }
    BOOL(1)
}

pub fn on_battery() -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).is_ok() && s.ACLineStatus == 0 }
}

/// Callback WinEvent (WINEVENT_OUTOFCONTEXT): user32 gọi trên chính thread đã cài hook,
/// qua vòng lặp message. Chỉ đẩy tín hiệu "kiểm tra lại trạng thái" (không gọi sync_state
/// trực tiếp trong callback để tránh tái nhập).
unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.0.is_null() || id_object != 0 || id_child != 0 {
        return;
    }
    crate::app::request_recheck();
}

/// WinEvent hook theo dõi đổi foreground / minimize / move-size. Nhờ đó việc pause
/// (fullscreen / maximized) xảy ra ngay khi sự kiện tới, không chờ nhịp poll 400 ms.
pub struct Hooks(Vec<HWINEVENTHOOK>);

impl Hooks {
    pub fn install() -> Hooks {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        // Chỉ nghe đúng 2 sự kiện cần cho pause: đổi cửa sổ foreground và hết thu nhỏ.
        // (Bản trước nghe cả khoảng FOREGROUND..MINIMIZEEND nên mọi sự kiện menu / chuột-capture /
        // kéo-thả / di chuyển-đổi kích thước / scroll của TẤT CẢ tiến trình đều gọi callback →
        // sync_state + EnumWindows liên tục ngay giữa lúc ứng dụng khác thu nhỏ/phóng to.)
        let ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZEEND),
        ];
        let mut hooks = Vec::new();
        for (ev_min, ev_max) in ranges {
            let hook = unsafe { SetWinEventHook(ev_min, ev_max, None, Some(on_win_event), 0, 0, flags) };
            if !hook.is_invalid() {
                hooks.push(hook);
            }
        }
        Hooks(hooks)
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            unsafe {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}

/// Cửa sổ foreground hiện tại có đang phủ kín màn hình chính không (vd. game fullscreen)?
/// Dùng cho phím tắt đổi nền: gặp game fullscreen thì đổi thẳng, không mở lớp phủ topmost
/// (lớp phủ gọi SetForegroundWindow sẽ cướp focus và đẩy game rớt khỏi toàn màn hình).
pub fn foreground_fullscreen(own_pid: u32) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() {
        return false;
    }
    let primary = crate::desktop::primary_monitor();
    let Some(primary_rect) = monitor_rect(primary) else {
        return false;
    };
    let settings = AppSettings {
        pause_on_fullscreen: true,
        pause_on_maximized: false,
        pause_on_battery: false,
        ..AppSettings::default()
    };
    let ctx = Ctx { settings: &settings, own_pid, primary, primary_rect, found: None };
    matches!(classify(fg, &ctx), Some(PauseReason::Fullscreen))
}

/// Quyết định có nên Hard Pause hay không (None = tiếp tục phát).
///
/// Kiểm tra cửa sổ foreground trước (rẻ nhất); nếu foreground không chặn (vd. đang
/// bấm vào taskbar/desktop) thì duyệt các cửa sổ top-level để thấy cửa sổ phóng to
/// còn nằm phía sau — nhờ đó Win+D (thu nhỏ hết) sẽ tự tiếp tục phát.
pub fn decide(settings: &AppSettings, own_pid: u32, primary: HMONITOR) -> Option<PauseReason> {
    if settings.pause_on_battery && on_battery() {
        return Some(PauseReason::Battery);
    }
    if !settings.pause_on_fullscreen && !settings.pause_on_maximized {
        return None;
    }
    let Some(primary_rect) = monitor_rect(primary) else {
        return None;
    };
    let mut ctx = Ctx { settings, own_pid, primary, primary_rect, found: None };
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_invalid() {
            if let Some(r) = classify(fg, &ctx) {
                return Some(r);
            }
        }
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.found
}
