//! Chức năng riêng của Windows: single-instance, khởi chạy player, tự khởi động cùng Windows.

use rwp_common::i18n::{tr, trf};
use std::cell::Cell;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, EnumThreadWindows, FindWindowW, GetCursorPos, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsZoomed, MessageBoxW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_WNDPROC, GWL_EXSTYLE, GWL_STYLE, MB_ICONERROR, MB_OK,
    MINMAXINFO, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SW_RESTORE, SW_SHOWNORMAL, WM_CANCELMODE, WM_CAPTURECHANGED, WM_GETMINMAXINFO,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_STYLECHANGING, WNDPROC, WS_BORDER,
    WS_CAPTION, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DLGFRAME, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME,
    WS_EX_STATICEDGE, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};

pub const WINDOW_TITLE: &str = "Sky Wallpaper";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("RustWallpaperPlayer");

const STRIP_STYLE: u32 = WS_CAPTION.0 | WS_THICKFRAME.0 | WS_BORDER.0 | WS_DLGFRAME.0;
const KEEP_STYLE: u32 =
    WS_POPUP.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0 | WS_SYSMENU.0 | WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0;
const STRIP_EX_STYLE: u32 =
    WS_EX_WINDOWEDGE.0 | WS_EX_DLGMODALFRAME.0 | WS_EX_CLIENTEDGE.0 | WS_EX_STATICEDGE.0;

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static PREV_WNDPROC: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy)]
struct ResizeDrag {
    edges: u8, // bit 0=W(1), bit 1=E(2), bit 2=N(4), bit 3=S(8)
    start_cursor: POINT,
    start_rect: RECT,
    min_w: i32,
    min_h: i32,
}

thread_local! {
    static ACTIVE_RESIZE: Cell<Option<ResizeDrag>> = const { Cell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe extern "system" fn enum_own_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let n = GetWindowTextW(hwnd, &mut buf).max(0) as usize;
    if n > 0 && WINDOW_TITLE.encode_utf16().eq(buf[..n].iter().copied()) {
        *(lparam.0 as *mut HWND) = hwnd;
        return BOOL(0);
    }
    BOOL(1)
}

fn find_own_hwnd() -> Option<HWND> {
    let cached = MAIN_HWND.load(Ordering::Acquire);
    if cached != 0 {
        return Some(HWND(cached as *mut std::ffi::c_void));
    }
    let mut found = HWND::default();
    unsafe {
        let _ = EnumThreadWindows(
            GetCurrentThreadId(),
            Some(enum_own_window),
            LPARAM(&mut found as *mut HWND as isize),
        );
    }
    if found.0.is_null() {
        return None;
    }
    MAIN_HWND.store(found.0 as isize, Ordering::Release);
    Some(found)
}

unsafe fn call_prev(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let prev = PREV_WNDPROC.load(Ordering::Acquire);
    if prev != 0 {
        let proc_fn: WNDPROC = Some(std::mem::transmute::<
            usize,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        >(prev as usize));
        CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn borderless_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_STYLECHANGING => {
            if lparam.0 != 0 {
                let ss = lparam.0 as *mut STYLESTRUCT;
                let idx = wparam.0 as i32;
                if idx == GWL_STYLE.0 {
                    (*ss).styleNew = ((*ss).styleNew & !STRIP_STYLE) | KEEP_STYLE;
                } else if idx == GWL_EXSTYLE.0 {
                    (*ss).styleNew &= !STRIP_EX_STYLE;
                }
            }
            call_prev(hwnd, msg, wparam, lparam)
        }
        // Giữ vùng client == toàn bộ cửa sổ (không chừa viền 1px kiểu shadow hack của winit).
        WM_NCCALCSIZE => LRESULT(0),
        // Cửa sổ WS_POPUP mặc định phóng to phủ cả taskbar; kẹp theo rcWork của màn hình hiện tại.
        WM_GETMINMAXINFO => {
            let res = call_prev(hwnd, msg, wparam, lparam);
            if lparam.0 != 0 {
                let mmi = lparam.0 as *mut MINMAXINFO;
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    (*mmi).ptMaxPosition.x = mi.rcWork.left - mi.rcMonitor.left;
                    (*mmi).ptMaxPosition.y = mi.rcWork.top - mi.rcMonitor.top;
                    (*mmi).ptMaxSize.x = mi.rcWork.right - mi.rcWork.left;
                    (*mmi).ptMaxSize.y = mi.rcWork.bottom - mi.rcWork.top;
                }
            }
            res
        }
        WM_MOUSEMOVE => {
            if let Some(st) = ACTIVE_RESIZE.with(Cell::get) {
                let mut cur = POINT::default();
                if GetCursorPos(&mut cur).is_ok() {
                    let dx = cur.x - st.start_cursor.x;
                    let dy = cur.y - st.start_cursor.y;
                    let (mut l, mut t, mut r, mut b) = (
                        st.start_rect.left,
                        st.start_rect.top,
                        st.start_rect.right,
                        st.start_rect.bottom,
                    );
                    if st.edges & 1 != 0 {
                        l = (st.start_rect.left + dx).min(r - st.min_w);
                    }
                    if st.edges & 2 != 0 {
                        r = (st.start_rect.right + dx).max(l + st.min_w);
                    }
                    if st.edges & 4 != 0 {
                        t = (st.start_rect.top + dy).min(b - st.min_h);
                    }
                    if st.edges & 8 != 0 {
                        b = (st.start_rect.bottom + dy).max(t + st.min_h);
                    }
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        l,
                        t,
                        r - l,
                        b - t,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
                return LRESULT(0);
            }
            call_prev(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            if ACTIVE_RESIZE.with(|c| c.take()).is_some() {
                let _ = ReleaseCapture();
            }
            // Luôn chuyển tiếp WM_LBUTTONUP để winit/egui nhả trạng thái giữ chuột.
            call_prev(hwnd, msg, wparam, lparam)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            ACTIVE_RESIZE.with(|c| c.set(None));
            call_prev(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            ACTIVE_RESIZE.with(|c| c.set(None));
            MAIN_HWND.store(0, Ordering::Release);
            call_prev(hwnd, msg, wparam, lparam)
        }
        _ => call_prev(hwnd, msg, wparam, lparam),
    }
}

/// Gỡ hoàn toàn WS_CAPTION / WS_THICKFRAME / WS_BORDER để Win32 và OpenGL WGL ICD
/// đồng nhất gốc tọa độ (0,0), triệt tiêu lỗi lệch 23px trên Win10 + Intel HD.
pub fn install_borderless_frame() -> bool {
    if MAIN_HWND.load(Ordering::Acquire) != 0 && PREV_WNDPROC.load(Ordering::Acquire) != 0 {
        return true;
    }
    let Some(hwnd) = find_own_hwnd() else {
        return false;
    };
    unsafe {
        if PREV_WNDPROC.load(Ordering::Acquire) == 0 {
            let prev = SetWindowLongPtrW(
                hwnd,
                GWLP_WNDPROC,
                borderless_wndproc as *const () as usize as isize,
            );
            if prev != 0 {
                PREV_WNDPROC.store(prev, Ordering::Release);
            }
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let next_style = (style & !STRIP_STYLE) | KEEP_STYLE;
        SetWindowLongPtrW(hwnd, GWL_STYLE, next_style as isize);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex & !STRIP_EX_STYLE) as isize);
        // Chỉ gọi SWP_FRAMECHANGED đúng MỘT lần lúc khởi động (gọi mỗi frame sẽ gây giật khi kéo).
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        // Win11 bo góc gốc (2 = DWMWCP_ROUND); Win10 tự bỏ qua.
        let corner: u32 = 2;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33),
            &corner as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
    true
}

/// Bắt đầu kéo đổi kích thước cửa sổ không viền bằng SetCapture (vì đã gỡ WS_THICKFRAME).
pub fn begin_resize(edges: u8, min_w_px: i32, min_h_px: i32) -> bool {
    let Some(hwnd) = find_own_hwnd() else {
        return false;
    };
    unsafe {
        if edges == 0 || IsZoomed(hwnd).as_bool() {
            return true;
        }
        let mut start_cursor = POINT::default();
        let mut start_rect = RECT::default();
        if GetCursorPos(&mut start_cursor).is_err() || GetWindowRect(hwnd, &mut start_rect).is_err() {
            return false;
        }
        ACTIVE_RESIZE.with(|c| {
            c.set(Some(ResizeDrag {
                edges,
                start_cursor,
                start_rect,
                min_w: min_w_px.max(320),
                min_h: min_h_px.max(240),
            }));
        });
        let _ = SetCapture(hwnd);
    }
    true
}

/// Trả về `false` nếu đã có Studio khác đang chạy (và đưa nó lên trước).
pub fn acquire_single_instance() -> bool {
    unsafe {
        let _ = CreateMutexW(None, true, w!("Local\\RustWallpaperStudio_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let title = wide(WINDOW_TITLE);
            if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
            return false;
        }
    }
    true
}

/// Đồng bộ màu Dark / Light cho DWM (menu hệ thống / viền Win11) của cửa sổ Studio.
/// Trả về `true` nếu tìm thấy đúng cửa sổ của tiến trình hiện tại và đã áp dụng.
pub fn apply_window_theme(is_dark: bool, header_bg: [u8; 3], text_color: [u8; 3]) -> bool {
    unsafe {
        let hwnd = if let Some(h) = find_own_hwnd() {
            h
        } else {
            let title = wide(WINDOW_TITLE);
            let Ok(h) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) else {
                return false;
            };
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != std::process::id() {
                return false;
            }
            h
        };
        let dark: i32 = i32::from(is_dark);
        let dark_ptr = &dark as *const i32 as *const std::ffi::c_void;
        let dark_len = std::mem::size_of::<i32>() as u32;
        // 20 = DWMWA_USE_IMMERSIVE_DARK_MODE (Win10 2004+ / Win11), fallback 19 (Win10 1809-1909).
        if DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), dark_ptr, dark_len).is_err() {
            let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(19), dark_ptr, dark_len);
        }
        // Win11: đồng bộ màu nền & chữ thanh tiêu đề theo theme của Studio (bỏ qua nếu Win10 không hỗ trợ).
        let colorref = |rgb: [u8; 3]| -> u32 {
            u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16)
        };
        let cap = colorref(header_bg);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(35),
            &cap as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let txt = colorref(text_color);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(36),
            &txt as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        true
    }
}

pub fn player_exe() -> PathBuf {
    std::env::current_exe()
        .map(|p| p.with_file_name("rwp-player.exe"))
        .unwrap_or_else(|_| PathBuf::from("rwp-player.exe"))
}

/// `reported` (đường dẫn do player báo qua IPC) có phải đúng `rwp-player.exe` nằm cạnh Studio này không.
/// Chuỗi rỗng (player cũ không báo) coi như không khớp.
pub fn is_own_player(reported: &str) -> bool {
    fn norm(p: &std::path::Path) -> String {
        let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        c.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase()
    }
    !reported.is_empty() && norm(std::path::Path::new(reported)) == norm(&player_exe())
}

/// Khởi chạy rwp-player ngầm (không cửa sổ).
pub fn spawn_player() -> Result<(), String> {
    let exe = player_exe();
    if !exe.is_file() {
        return Err(trf("Không tìm thấy {0}", &[exe.display().to_string()]));
    }
    std::process::Command::new(&exe)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| trf("Không chạy được rwp-player: {0}", &[e.to_string()]))
}

/// Đọc chuỗi giá trị của khóa `Run\RustWallpaperPlayer` (None nếu chưa có).
fn read_run_value() -> Option<String> {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_QUERY_VALUE, &mut key).is_err() {
            return None;
        }
        let mut bytes: u32 = 0;
        let q = RegQueryValueExW(key, RUN_VALUE, None, None, None, Some(&mut bytes));
        if q.is_err() || bytes == 0 {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; bytes as usize];
        let r = RegQueryValueExW(key, RUN_VALUE, None, None, Some(buf.as_mut_ptr()), Some(&mut bytes));
        let _ = RegCloseKey(key);
        if r.is_err() {
            return None;
        }
        buf.truncate(bytes as usize);
        let units: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_string())
    }
}

/// Lệnh tự khởi động đúng cho bản đang cài (player nằm cạnh Studio).
fn run_command() -> String {
    format!("\"{}\"", player_exe().display())
}

/// Khóa `Run` có đang bật không (chỉ đọc, không tự ghi Registry).
pub fn autostart_enabled() -> bool {
    read_run_value().is_some()
}

/// Gọi một lần khi khởi động Studio: nếu khóa `Run` đang bật nhưng trỏ sai bản, tự sửa lại.
pub fn repair_autostart_if_needed() {
    let Some(value) = read_run_value() else {
        return;
    };
    if value != run_command() {
        let _ = set_autostart(true);
    }
}

/// Ghi/xóa `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\RustWallpaperPlayer`.
pub fn set_autostart(enable: bool) -> Result<(), String> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key)
            .ok()
            .map_err(|e| trf("Không mở được khóa Run: {0}", &[e.to_string()]))?;
        let result = if enable {
            let cmd: Vec<u16> = std::ffi::OsString::from(run_command())
                .encode_wide()
                .chain(Some(0))
                .collect();
            let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, cmd.len() * 2);
            RegSetValueExW(key, RUN_VALUE, None, REG_SZ, Some(bytes)).ok()
        } else {
            let r = RegDeleteValueW(key, RUN_VALUE);
            // Không có giá trị sẵn cũng coi như thành công. Không gọi
            // `autostart_enabled()` ở đây: hàm đó có thể ghi lại khóa Run.
            if r == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                r.ok()
            }
        };
        let _ = RegCloseKey(key);
        result.map_err(|e| trf("Không ghi được khóa Run: {0}", &[e.to_string()]))
    }
}

/// Ghi một dòng chẩn đoán vào `studio.log` (cùng thư mục `settings.json`).
pub fn log_studio(msg: &str) -> String {
    let dir = rwp_common::paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("studio.log");
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = writeln!(f, "[{h:02}:{m:02}:{s:02} UTC] rwp-studio {}: {msg}", env!("CARGO_PKG_VERSION"));
    }
    path.display().to_string()
}

/// Hộp thoại lỗi gốc của Windows — dùng khi cửa sổ GUI (OpenGL) không khởi tạo được.
pub fn show_error_box(text: &str) {
    let title = wide(WINDOW_TITLE);
    let body = wide(text);
    unsafe {
        let _ = MessageBoxW(None, PCWSTR(body.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONERROR);
    }
}

// ------------------------------------------------------------ Ảnh màn hình khóa (CHƯA biên dịch, chưa chạy thử)

/// Đặt một ảnh TĨNH làm hình nền màn hình khóa, bằng API chính thức của Windows
/// (`Windows.System.UserProfile.LockScreen`). Không cần quyền admin.
///
/// ĐÂY KHÔNG PHẢI NỀN ĐỘNG: Windows không cho phát video ở màn hình khóa qua API này,
/// chỉ đặt được một ảnh tĩnh. Dùng để thay cho việc chờ mod Windhawk, trong lúc bước
/// "nền động thật ở màn hình khóa" (xem relaunch_as_admin bên dưới) còn đang xem xét.
///
/// Ghi chú để biên dịch: crate rwp-studio cần bật thêm các feature sau của crate `windows`
/// trong Cargo.toml (cùng chỗ đã bật Win32_UI_WindowsAndMessaging...): "Storage", "Foundation",
/// "System_UserProfile". Nếu lỗi kiểu dữ liệu ở dòng SetImageFileAsync (đòi IStorageFile),
/// đổi `&file` thành `&file.cast::<windows::Storage::IStorageFile>().map_err(|e| e.to_string())?`.
pub fn set_lock_screen_image(image_path: &Path) -> Result<String, String> {
    let path_hstr = HSTRING::from(image_path.to_string_lossy().as_ref());
    let file = StorageFile::GetFileFromPathAsync(&path_hstr)
        .map_err(|e| trf("Không mở được ảnh: {0}", &[e.to_string()]))?
        .join()
        .map_err(|e| trf("Không mở được ảnh: {0}", &[e.to_string()]))?;
    LockScreen::SetImageFileAsync(&file)
        .map_err(|e| trf("Không đặt được ảnh màn hình khóa: {0}", &[e.to_string()]))?
        .join()
        .map_err(|e| trf("Không đặt được ảnh màn hình khóa: {0}", &[e.to_string()]))?;
    Ok(tr("Đã đặt ảnh màn hình khóa."))
}

// ------------------------------------------------------------ Yêu cầu quyền admin (chưa dùng ở đâu)

/// Khởi chạy lại CHÍNH Studio với quyền admin (hộp thoại UAC chuẩn của Windows, verb "runas").
/// Tiến trình hiện tại không tự có quyền admin — cái mới mở ra mới có; `args` là tham số dòng
/// lệnh truyền cho lần chạy đó (ví dụ để Studio biết đang chạy ở "chế độ cài đặt nâng cao" và
/// làm xong thì tự thoát, thay vì mở cả cửa sổ Studio dưới quyền admin).
///
/// Hàm này CHƯA được gắn vào nút nào trong giao diện — xem phần "nền động ở màn hình khóa"
/// trong ghi chú kỹ thuật: việc nó sẽ làm sau khi có quyền admin (nạp mã vào LogonUI.exe) chưa viết,
/// vì cách làm duy nhất hiện biết (AppInit_DLLs hoặc Debugger key trong Image File Execution
/// Options) là đúng kỹ thuật mà phần mềm độc hại hay dùng để bám vào máy, nên dễ bị Windows
/// Defender chặn và nếu làm sai có thể làm hỏng luôn màn hình đăng nhập.
#[allow(dead_code)]
pub fn relaunch_as_admin(args: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Không lấy được đường dẫn Studio: {e}"))?;
    let exe_w = wide(&exe.to_string_lossy());
    let args_w = wide(args);
    unsafe {
        let r = ShellExecuteW(None, w!("runas"), PCWSTR(exe_w.as_ptr()), PCWSTR(args_w.as_ptr()), None, SW_SHOWNORMAL);
        // ShellExecuteW trả về giá trị > 32 nếu thành công; <= 32 là lỗi (kể cả khi người dùng bấm "Không" ở hộp UAC).
        if (r.0 as usize) <= 32 {
            return Err("Không có quyền admin (có thể đã bấm Không ở hộp thoại UAC).".to_string());
        }
    }
    Ok(())
}

/// Mở địa chỉ https bằng trình duyệt mặc định (eframe ở đây không bật tính năng mở link).
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let url_w = wide(url);
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(url_w.as_ptr()), PCWSTR::null(), None, SW_SHOWNORMAL);
    }
}
