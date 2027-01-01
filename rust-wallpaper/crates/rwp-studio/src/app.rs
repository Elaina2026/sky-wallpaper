//! Giao diện egui: tab Thư viện + tab Mẫu + tab Hồ sơ + tab Cài đặt + thanh trạng thái.

use crate::online::{self, Sample};
use crate::theme::{self, ThemePalette, WindowIcon};
use crate::worker::{self, fmt_bytes, ConvMode, Converted, Meta};
use eframe::egui::{self, Color32, RichText, Stroke};
use rwp_common::i18n::{self, tr, trf, Lang};
use rwp_common::settings::{
    ThemeMode, DEFAULT_BG_COLOR, DEFAULT_LIGHT_BG_COLOR, DEFAULT_LIGHT_TEXT_COLOR, DEFAULT_TEXT_COLOR,
};
use rwp_common::{paths, AppSettings, CustomCodec, PauseReason, PlayerState, ResolutionPreset, StatusInfo};
use rwp_compiler::{optimal_codec_for_size, CompileError, Progress};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Library,
    Samples,
    Profile,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SampleSort {
    Popular,
    Downloads,
    Likes,
    Name,
}

impl SampleSort {
    fn label(self) -> String {
        match self {
            SampleSort::Popular => tr("Phổ biến"),
            SampleSort::Downloads => tr("Tải nhiều"),
            SampleSort::Likes => tr("Yêu thích"),
            SampleSort::Name => tr("Tên A–Z"),
        }
    }
}

struct LibEntry {
    path: PathBuf,
    name: String,
    header: Result<Meta, String>,
    size: u64,
    /// Khóa cache thumbnail (đường dẫn .rwp dạng chuỗi), tính sẵn một lần.
    key: String,
    /// Khóa đường dẫn đã chuẩn hóa (không gọi `canonicalize()` lại mỗi frame).
    norm_key: String,
    /// Dòng thông số ngắn dưới tên thẻ.
    short_info: String,
    /// Dòng thông số đầy đủ hiện khi rê chuột lên thẻ.
    info: String,
}

struct ConvJob {
    input_name: String,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<Option<Progress>>>,
    done: Arc<AtomicBool>,
    started: Instant,
}

struct DecodedImage {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

enum UiMsg {
    Update(Option<String>),
    Profile(String, Result<online::Profile, String>),
    Updating(Result<(), String>),
    LoginCode(String),
    LoggedIn(Result<String, String>),
    Samples(Result<Vec<Sample>, String>),
    Stats(online::Stats),
    Liked(String, bool, Result<u64, String>),
    NameSaved(Result<String, String>),
    Downloaded(Result<PathBuf, String>),
    /// Kết quả tải + giải mã ảnh thu nhỏ của video mẫu (`None` = lỗi mạng/ảnh hỏng).
    Thumb(String, Option<Vec<u8>>, Option<DecodedImage>),
    /// Kết quả giải mã lại ảnh thu nhỏ mẫu từ `online_bytes`.
    OnlineThumbDecoded(String, Option<DecodedImage>),
    /// Kết quả giải mã thumbnail thư viện ở luồng nền.
    LibThumb(String, Option<DecodedImage>),
    /// Kết quả giải mã ảnh nền lớn (hero) ở luồng nền, kèm số thế hệ chống lệch ảnh.
    HeroThumb(u64, PathBuf, Option<DecodedImage>),
    /// Kết quả giải mã ảnh nền mặc định ở luồng nền.
    DefaultBg(Option<DecodedImage>),
    /// Kết quả giải mã ảnh đại diện ở luồng nền.
    AvatarDecoded(String, Option<DecodedImage>),
    Submitted(Result<(), String>),
    Status(Result<StatusInfo, String>),
    Picked(Option<PathBuf>),
    PickedSubmit(Option<PathBuf>),
    /// Kết quả chuyển đổi và ghi chú (nếu có).
    ConvertDone(Result<Converted, CompileError>, Option<String>),
    Applied(Result<PathBuf, String>),
    Deleted(Vec<PathBuf>, Result<String, String>),
    Info(Result<String, String>),
    /// Lỗi nền (vd. đồng bộ cài đặt lúc chạy): không xóa cờ `busy` hay ghi đè `self.settings`.
    BgError(String),
    /// Kết quả đặt ảnh màn hình khóa. Chuỗi `Ok` rỗng = người dùng bấm Hủy, không hiện thông báo.
    LockImageSet(Result<String, String>),
}

pub struct StudioApp {
    logo: Option<egui::TextureHandle>,
    tab: Tab,
    settings: AppSettings,
    palette: ThemePalette,
    applied_palette: Option<ThemePalette>,
    lib: Vec<LibEntry>,
    cache_bytes: u64,
    status: Option<Result<StatusInfo, String>>,
    job: Option<ConvJob>,
    notice: Option<(String, bool)>, // (nội dung, là lỗi?)
    confirm_delete_all: bool,
    picking: bool,
    picking_submit: bool,
    /// Đang chọn ảnh cho màn hình khóa (riêng với `picking`, vì đó là chọn video).
    picking_lock: bool,
    busy: bool,
    /// FPS tối đa của tệp .rwp khi chuyển đổi (15/30/60/120/240).
    convert_fps: u32,
    convert_mode: ConvMode,
    /// Cài đặt đã đổi nhưng chưa ghi ra đĩa (đang kéo chuột trên ô số / bảng màu).
    settings_dirty: bool,
    /// Theo dõi riêng việc bật/tắt khởi động cùng hệ thống qua nhiều khung khi đang giữ chuột.
    autostart_dirty: bool,
    user: Option<String>,
    login_code: Option<String>,
    /// Hồ sơ công khai đã tải trong phiên này, theo id GitHub.
    people: HashMap<String, Person>,
    /// Đang xem hồ sơ của ai trong tab Mẫu.
    viewing: Option<String>,
    stats: online::Stats,
    stats_loaded: bool,
    liking: HashSet<String>,
    name_draft: Option<String>,
    saving_name: bool,
    logging_in: bool,
    samples: Option<Result<Vec<Sample>, String>>,
    sample_search: String,
    sample_sort: SampleSort,
    downloading: bool,
    /// Thumbnail thư viện (khóa theo đường dẫn .rwp), có giới hạn LRU.
    thumbs: HashMap<String, egui::TextureHandle>,
    /// Thứ tự dùng gần nhất của thumbnail thư viện (cũ nhất ở đầu).
    thumb_order: Vec<String>,
    lib_thumb_pending: HashSet<String>,
    lib_thumb_failed: HashSet<String>,
    /// Thumbnail video mẫu online đang giữ trên GPU (khóa theo URL ảnh).
    online_thumbs: HashMap<String, egui::TextureHandle>,
    online_thumb_order: Vec<String>,
    /// Bytes ảnh nén của thumbnail mẫu đã tải (LRU giới hạn) để dựng lại texture khi cuộn lại.
    online_bytes: HashMap<String, Vec<u8>>,
    online_bytes_order: Vec<String>,
    online_pending: HashSet<String>,
    online_decode_pending: HashSet<String>,
    online_failed: HashSet<String>,
    /// Thứ tự dùng gần nhất của ảnh đại diện (cũ nhất ở đầu).
    avatar_order: Vec<String>,
    avatar_pending: HashSet<String>,
    /// Ảnh nền cỡ lớn của video đang chọn (chỉ giữ một texture).
    hero_thumb: Option<egui::TextureHandle>,
    hero_for: Option<PathBuf>,
    hero_gen: u64,
    default_bg: Option<egui::TextureHandle>,
    default_bg_loading: bool,
    /// Đang ghi phím tắt cho dòng nào: Some(0) = kế tiếp, Some(1) = trước đó.
    recording_hotkey: Option<u8>,
    /// Ba ô cam kết khi cửa sổ điều khoản đang mở.
    terms: Option<[bool; 3]>,
    submitting: bool,
    /// Video đã chọn để gửi và tên đang gõ.
    submit_draft: Option<(PathBuf, String)>,
    update: Option<String>,
    updating: bool,
    /// Vùng nút điều khiển cửa sổ ở góc trên phải để `resize_edges` không cướp thao tác bấm.
    title_controls_rect: egui::Rect,
    /// Ghi nhớ chế độ 1 hàng / 2 hàng của thanh tiêu đề để tránh dao động qua lại.
    header_one_row: bool,
    /// Đã cài subclass gỡ khung gốc Win32 cho cửa sổ hợp nhất hay chưa.
    win_frame_installed: bool,
    /// Đã đồng bộ màu thanh tiêu đề gốc Windows (DWM) cho palette hiện tại hay chưa.
    win_theme_applied: bool,
    tx: Sender<UiMsg>,
    rx: Receiver<UiMsg>,
    /// Mốc vẽ thêm một khung sau khung đầu để driver nhả buffer tạm.
    settle_until: Option<Instant>,
    settled: bool,
}

const DEFAULT_BG: &[u8] = include_bytes!("../assets/default_bg.jpg");
// Phông chữ viết tay Great Vibes (giấy phép OFL, xem assets/GreatVibes-OFL.txt).
const SCRIPT_FONT: &[u8] = include_bytes!("../assets/GreatVibes-Regular.ttf");

/// Giới hạn số thumbnail thư viện giữ trong bộ nhớ đệm (LRU).
const MAX_LIB_THUMBS: usize = 24;
const THUMB_MAX_W: u32 = 640;
const THUMB_MAX_H: u32 = 360;
const HERO_MAX_W: u32 = 1280;
const HERO_MAX_H: u32 = 720;
const MAX_ONLINE_THUMBS: usize = 16;
const MAX_ONLINE_BYTES: usize = 48;
const MAX_INFLIGHT_THUMBS: usize = 6;
const MAX_AVATARS: usize = 16;
const AVATAR_MAX: u32 = 160;
const ICON_UI_W: u32 = 64;
const ICON_UI_H: u32 = 64;
const TITLE_BTN_W: f32 = 36.0;
const TITLE_BTN_H: f32 = 30.0;

#[derive(Default)]
struct Person {
    data: Option<Result<online::Profile, String>>,
    texture: Option<egui::TextureHandle>,
    no_avatar: bool,
}

fn decode_image_bytes(bytes: &[u8], max_w: u32, max_h: u32) -> Option<DecodedImage> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max_w || img.height() > max_h {
        img.thumbnail(max_w, max_h)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(DecodedImage {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        rgba: rgba.into_raw(),
    })
}

fn decode_image_path(path: &Path, max_w: u32, max_h: u32) -> Option<DecodedImage> {
    let img = image::open(path).ok()?;
    let img = if img.width() > max_w || img.height() > max_h {
        img.thumbnail(max_w, max_h)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(DecodedImage {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        rgba: rgba.into_raw(),
    })
}

fn upload_texture(ctx: &egui::Context, name: String, decoded: DecodedImage) -> egui::TextureHandle {
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied([decoded.width, decoded.height], &decoded.rgba),
        egui::TextureOptions::LINEAR,
    )
}

/// UV cắt ảnh kiểu `object-fit: cover`, tránh chia cho 0 hoặc NaN khi kích thước rỗng.
fn cover_uv(tex_size: egui::Vec2, dst_size: egui::Vec2) -> egui::Rect {
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 || dst_size.x <= 0.0 || dst_size.y <= 0.0 {
        return egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    }
    let tex_aspect = tex_size.x / tex_size.y;
    let dst_aspect = dst_size.x / dst_size.y;
    let r = tex_aspect / dst_aspect;
    if !r.is_finite() || r <= 0.0 {
        return egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    }
    egui::Rect::from_center_size(egui::pos2(0.5, 0.5), egui::vec2((1.0 / r).min(1.0), r.min(1.0)))
}

/// Cửa sổ không có viền hệ thống nên tự bắt kéo cạnh để đổi cỡ (tránh cướp click của nút Đóng/Phóng to/popup).
fn resize_edges(ui: &egui::Ui, skip_rect: egui::Rect) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    let r = ui.max_rect();
    let Some(p) = ui.input(|i| i.pointer.hover_pos()) else { return };
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    if skip_rect.expand(1.0).contains(p) || egui::Popup::is_any_open(ui.ctx()) {
        return;
    }
    let margin = 4.0;
    let (w, e, n, s) = (
        p.x < r.left() + margin,
        p.x > r.right() - margin,
        p.y < r.top() + margin,
        p.y > r.bottom() - margin,
    );
    let (dir, cursor) = match (w, e, n, s) {
        (true, _, true, _) => (D::NorthWest, C::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, C::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, C::ResizeNeSw),
        (_, true, _, true) => (D::SouthEast, C::ResizeNwSe),
        (true, ..) => (D::West, C::ResizeHorizontal),
        (_, true, ..) => (D::East, C::ResizeHorizontal),
        (_, _, true, _) => (D::North, C::ResizeVertical),
        (_, _, _, true) => (D::South, C::ResizeVertical),
        _ => return,
    };
    let edges_mask = u8::from(w) | (u8::from(e) << 1) | (u8::from(n) << 2) | (u8::from(s) << 3);
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        let ppp = ui.ctx().pixels_per_point();
        let min_w = (680.0 * ppp).round() as i32;
        let min_h = (520.0 * ppp).round() as i32;
        if !crate::sys::begin_resize(edges_mask, min_w, min_h) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

fn section(ui: &mut egui::Ui, p: &ThemePalette, add: impl FnOnce(&mut egui::Ui)) {
    theme::card_frame(p, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(4.0);
}

fn size_input(ui: &mut egui::Ui, p: &ThemePalette, name: &str, value: &mut u32) {
    ui.label(RichText::new(name).color(p.text_muted));
    ui.add_sized([120.0, 32.0], egui::DragValue::new(value).range(128..=4096).speed(2.0).suffix(" px"));
}

fn title_icon_button(ui: &mut egui::Ui, p: &ThemePalette, icon: WindowIcon, tooltip: &str, danger: bool) -> egui::Response {
    let size = egui::vec2(TITLE_BTN_W, TITLE_BTN_H);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let hovered = resp.hovered();
    let active = resp.is_pointer_button_down_on();
    let bg = if danger && hovered {
        p.close_btn_hover
    } else if active {
        p.window_btn_hover.gamma_multiply(1.4)
    } else if hovered {
        p.window_btn_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if danger && hovered { Color32::WHITE } else { p.window_btn_fg };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 7.0, bg);
    }
    theme::paint_window_icon(ui.painter(), rect, icon, fg);
    resp.on_hover_text(tooltip)
}

fn dismiss_button(ui: &mut egui::Ui, p: &ThemePalette) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, p.window_btn_hover);
    }
    theme::paint_window_icon(ui.painter(), rect, WindowIcon::Dismiss, p.text_muted);
    resp.on_hover_text(tr("Đóng"))
}

/// Dòng chào khi thư viện còn trống, theo thứ tự ngôn ngữ của `i18n::ALL`.
fn start_title() -> &'static str {
    [
        "Bắt đầu hành trình của bạn",
        "Start your journey",
        "开启你的旅程",
        "Comienza tu viaje",
        "अपनी यात्रा शुरू करें",
        "ابدأ رحلتك",
        "Commencez votre voyage",
        "Comece sua jornada",
        "Начните своё путешествие",
        "あなたの旅を始めよう",
        "Beginne deine Reise",
        "여정을 시작하세요",
        "Mulai perjalananmu",
        "Yolculuğuna başla",
        "Inizia il tuo viaggio",
    ][i18n::get() as usize]
}

fn show_start_title(ui: &mut egui::Ui, p: &ThemePalette) {
    let avail_w = (ui.available_width() - 32.0).max(200.0);
    let mut size = (avail_w * 0.072).clamp(38.0, 68.0);
    if matches!(i18n::get(), Lang::Zh | Lang::Hi | Lang::Ar | Lang::Ja | Lang::Ko) {
        size *= 0.68;
    }
    let layout = |size: f32| {
        let font = egui::FontId::new(size, egui::FontFamily::Name("script".into()));
        let mut job = egui::text::LayoutJob::simple(start_title().to_owned(), font, p.text_on_hero, avail_w);
        job.halign = egui::Align::Center;
        ui.painter().layout_job(job)
    };
    let mut galley = layout(size);
    while size > 28.0 && galley.rect.height() > 110.0 {
        size *= 0.9;
        galley = layout(size);
    }
    let h = galley.rect.height() + 8.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
    let pos = egui::pos2(rect.center().x, rect.top() + 4.0);
    ui.painter().galley_with_override_text_color(pos + egui::vec2(0.0, 2.0), galley.clone(), Color32::from_black_alpha(190));
    ui.painter().galley(pos, galley, p.text_on_hero);
}

/// Nhãn nổi trên vùng ảnh nền hero (có bóng nhẹ để rõ trên cả Dark lẫn Light mode).
fn show_hero_label(ui: &mut egui::Ui, text: &str, size: f32, p: &ThemePalette) {
    let font = egui::FontId::proportional(size);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, p.text_on_hero);
    let (rect, _) = ui.allocate_exact_size(galley.size() + egui::vec2(2.0, 2.0), egui::Sense::hover());
    ui.painter().galley_with_override_text_color(rect.min + egui::vec2(0.0, 1.0), galley.clone(), Color32::from_black_alpha(165));
    ui.painter().galley(rect.min, galley, p.text_on_hero);
}

// Theo thứ tự ngôn ngữ của `i18n::ALL`.
const NAME_LABEL: [&str; 15] = ["Tên hiển thị", "Display name", "显示名称", "Nombre visible", "प्रदर्शित नाम", "الاسم المعروض", "Nom affiché", "Nome de exibição", "Отображаемое имя", "表示名", "Anzeigename", "표시 이름", "Nama tampilan", "Görünen ad", "Nome visualizzato"];
const SAVE_LABEL: [&str; 15] = ["Lưu", "Save", "保存", "Guardar", "सहेजें", "حفظ", "Enregistrer", "Salvar", "Сохранить", "保存", "Speichern", "저장", "Simpan", "Kaydet", "Salva"];

/// Đưa `key` về cuối hàng LRU (mới dùng nhất); chưa có trong hàng thì thêm vào cuối.
fn touch_order(order: &mut Vec<String>, key: &str) {
    if let Some(pos) = order.iter().position(|k| k == key) {
        let k = order.remove(pos);
        order.push(k);
    } else {
        order.push(key.to_owned());
    }
}

fn paint_avatar(ui: &egui::Ui, r: egui::Rect, texture: Option<&egui::TextureHandle>, login: &str, p: &ThemePalette) {
    match texture {
        Some(t) => egui::Image::new(t).corner_radius(r.width() / 2.0).paint_at(ui, r),
        None => {
            ui.painter().circle_filled(r.center(), r.width() / 2.0, p.widget_hover);
            let first: String = login.chars().take(1).flat_map(char::to_uppercase).collect();
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, first, egui::FontId::proportional(r.width() * 0.45), p.text);
        }
    }
}

/// Nạp phông hệ thống: trên Windows dùng Segoe UI (và CJK/Indic khi đúng ngôn ngữ);
/// trên Linux dùng Liberation/DejaVu/Noto Sans để hiển thị đầy đủ dấu tiếng Việt.
pub(crate) fn setup_fonts(ctx: &egui::Context, lang: Lang) {
    let mut fonts = egui::FontDefinitions::default();

    #[cfg(windows)]
    {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let mut wanted: Vec<(&str, Vec<&str>)> =
            vec![("segoeui", vec!["segoeui.ttf"]), ("seguisym", vec!["seguisym.ttf"])];
        if lang == Lang::Ja {
            wanted.push(("ja", vec!["YuGothR.ttc", "meiryo.ttc", "msgothic.ttc"]));
        }
        if matches!(lang, Lang::Zh | Lang::Ja) {
            wanted.push(("cjk", vec!["msyh.ttc", "msyh.ttf", "simsun.ttc"]));
        }
        if lang == Lang::Ko {
            wanted.push(("ko", vec!["malgun.ttf", "gulim.ttc"]));
        }
        if lang == Lang::Hi {
            wanted.push(("indic", vec!["Nirmala.ttf", "Nirmala.ttc", "NirmalaUI.ttf"]));
        }
        for (key, files) in wanted {
            let found = files.iter().find_map(|f| std::fs::read(PathBuf::from(&windir).join("Fonts").join(f)).ok());
            let Some(bytes) = found else { continue };
            fonts.font_data.insert(key.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                let list = fonts.families.entry(fam).or_default();
                if key == "segoeui" {
                    list.insert(0, key.to_owned());
                } else {
                    list.push(key.to_owned());
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = lang;
        let candidates: [(&str, &[&str]); 2] = [
            (
                "sys_sans",
                &[
                    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans.ttf",
                ],
            ),
            (
                "sys_cjk",
                &[
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
                ],
            ),
        ];
        for (key, paths_list) in candidates {
            if key == "sys_cjk" && !matches!(lang, Lang::Zh | Lang::Ja | Lang::Ko) {
                continue;
            }
            let Some(bytes) = paths_list.iter().find_map(|p| std::fs::read(p).ok()) else { continue };
            fonts.font_data.insert(key.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                let list = fonts.families.entry(fam).or_default();
                if key == "sys_sans" {
                    list.insert(0, key.to_owned());
                } else {
                    list.push(key.to_owned());
                }
            }
        }
    }

    fonts.font_data.insert("script".to_owned(), Arc::new(egui::FontData::from_static(SCRIPT_FONT)));
    let mut script = vec!["script".to_owned()];
    script.extend(fonts.families.get(&egui::FontFamily::Proportional).into_iter().flatten().cloned());
    fonts.families.insert(egui::FontFamily::Name("script".into()), script);
    ctx.set_fonts(fonts);
}

/// Tên phím trong chuỗi phím tắt (khớp với `rwp_common::hotkey::key_code`).
fn hotkey_key_name(k: egui::Key) -> Option<&'static str> {
    use egui::Key as K;
    Some(match k {
        K::ArrowLeft => "Left",
        K::ArrowRight => "Right",
        K::ArrowUp => "Up",
        K::ArrowDown => "Down",
        K::Space => "Space",
        K::Enter => "Enter",
        K::Tab => "Tab",
        K::Home => "Home",
        K::End => "End",
        K::PageUp => "PageUp",
        K::PageDown => "PageDown",
        K::Insert => "Insert",
        K::Delete => "Delete",
        K::F1 => "F1",
        K::F2 => "F2",
        K::F3 => "F3",
        K::F4 => "F4",
        K::F5 => "F5",
        K::F6 => "F6",
        K::F7 => "F7",
        K::F8 => "F8",
        K::F9 => "F9",
        K::F10 => "F10",
        K::F11 => "F11",
        K::F12 => "F12",
        K::A => "A",
        K::B => "B",
        K::C => "C",
        K::D => "D",
        K::E => "E",
        K::F => "F",
        K::G => "G",
        K::H => "H",
        K::I => "I",
        K::J => "J",
        K::K => "K",
        K::L => "L",
        K::M => "M",
        K::N => "N",
        K::O => "O",
        K::P => "P",
        K::Q => "Q",
        K::R => "R",
        K::S => "S",
        K::T => "T",
        K::U => "U",
        K::V => "V",
        K::W => "W",
        K::X => "X",
        K::Y => "Y",
        K::Z => "Z",
        K::Num0 => "0",
        K::Num1 => "1",
        K::Num2 => "2",
        K::Num3 => "3",
        K::Num4 => "4",
        K::Num5 => "5",
        K::Num6 => "6",
        K::Num7 => "7",
        K::Num8 => "8",
        K::Num9 => "9",
        _ => return None,
    })
}

fn default_colors_for(is_dark: bool) -> ([u8; 3], [u8; 3]) {
    if is_dark {
        (DEFAULT_BG_COLOR, DEFAULT_TEXT_COLOR)
    } else {
        (DEFAULT_LIGHT_BG_COLOR, DEFAULT_LIGHT_TEXT_COLOR)
    }
}

fn is_valid_fps(fps: u32) -> bool {
    matches!(fps, 15 | 30 | 60 | 120 | 240)
}

fn tokenize_query(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|s| !s.is_empty())
        .collect()
}

fn sample_matches(sample: &Sample, display_name: &str, tokens: &[String]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let name_lc = sample.name.to_lowercase();
    let author_lc = sample.author.to_lowercase();
    let disp_lc = display_name.to_lowercase();
    tokens.iter().all(|tok| {
        let handle = tok.trim_start_matches('@');
        name_lc.contains(tok.as_str())
            || (!handle.is_empty() && author_lc.contains(handle))
            || disp_lc.contains(tok.as_str())
    })
}

fn sort_sample_refs(shown: &mut Vec<&Sample>, stats: &online::Stats, sort: SampleSort) {
    shown.sort_by(|a, b| {
        let id_a = online::sample_id(&a.url);
        let id_b = online::sample_id(&b.url);
        let likes_a = stats.likes.get(id_a).copied().unwrap_or(0);
        let likes_b = stats.likes.get(id_b).copied().unwrap_or(0);
        let dl_a = stats.downloads.get(id_a).copied().unwrap_or(0);
        let dl_b = stats.downloads.get(id_b).copied().unwrap_or(0);
        match sort {
            SampleSort::Popular => (likes_b + dl_b)
                .cmp(&(likes_a + dl_a))
                .then_with(|| dl_b.cmp(&dl_a))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SampleSort::Downloads => dl_b
                .cmp(&dl_a)
                .then_with(|| likes_b.cmp(&likes_a))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SampleSort::Likes => likes_b
                .cmp(&likes_a)
                .then_with(|| dl_b.cmp(&dl_a))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SampleSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        }
    });
}

impl StudioApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut settings = AppSettings::load();
        crate::sys::repair_autostart_if_needed();
        settings.autostart = crate::sys::autostart_enabled();

        let lang = i18n::resolve(&settings.language);
        i18n::set(lang);
        setup_fonts(&cc.egui_ctx, lang);

        let is_dark = theme::resolve_is_dark(settings.theme_mode, cc.egui_ctx.system_theme());
        let palette = theme::build_palette(is_dark, settings.bg_color, settings.text_color, false);
        theme::apply_visuals(&cc.egui_ctx, &palette);
        let win_frame_installed = crate::sys::install_borderless_frame();

        let (tx, rx) = channel();
        worker::cleanup_partials();

        // Luồng thăm dò trạng thái daemon. Chỉ báo vẽ lại khi trạng thái thực sự đổi.
        {
            let tx = tx.clone();
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                if let Err(e) = worker::ensure_player() {
                    let _ = tx.send(UiMsg::BgError(e));
                    ctx.request_repaint();
                }
                let mut last: Option<Result<StatusInfo, String>> = None;
                loop {
                    let r = worker::get_status().map_err(|e| e.to_string());
                    if last.as_ref() != Some(&r) {
                        if tx.send(UiMsg::Status(r.clone())).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                        last = Some(r);
                    }
                    std::thread::sleep(Duration::from_millis(1000));
                }
            });
        }

        if settings.check_updates {
            let tx = tx.clone();
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(UiMsg::Update(online::check_update()));
                ctx.request_repaint();
            });
        }

        let convert_fps = if is_valid_fps(settings.fps) { settings.fps } else { 60 };
        let mut app = StudioApp {
            logo: None,
            tab: Tab::Library,
            settings,
            palette,
            applied_palette: Some(palette),
            lib: Vec::new(),
            cache_bytes: 0,
            status: None,
            job: None,
            notice: None,
            confirm_delete_all: false,
            picking: false,
            picking_submit: false,
            picking_lock: false,
            busy: false,
            convert_fps,
            convert_mode: ConvMode::Gpu,
            settings_dirty: false,
            autostart_dirty: false,
            user: online::saved_user(),
            login_code: None,
            people: HashMap::new(),
            viewing: None,
            stats: Default::default(),
            stats_loaded: false,
            liking: HashSet::new(),
            name_draft: None,
            saving_name: false,
            logging_in: false,
            samples: None,
            sample_search: String::new(),
            sample_sort: SampleSort::Popular,
            downloading: false,
            thumbs: HashMap::new(),
            thumb_order: Vec::new(),
            lib_thumb_pending: HashSet::new(),
            lib_thumb_failed: HashSet::new(),
            online_thumbs: HashMap::new(),
            online_thumb_order: Vec::new(),
            online_bytes: HashMap::new(),
            online_bytes_order: Vec::new(),
            online_pending: HashSet::new(),
            online_decode_pending: HashSet::new(),
            online_failed: HashSet::new(),
            avatar_order: Vec::new(),
            avatar_pending: HashSet::new(),
            hero_thumb: None,
            hero_for: None,
            hero_gen: 0,
            default_bg: None,
            default_bg_loading: false,
            recording_hotkey: None,
            terms: None,
            submitting: false,
            submit_draft: None,
            update: None,
            updating: false,
            title_controls_rect: egui::Rect::NOTHING,
            header_one_row: false,
            win_frame_installed,
            win_theme_applied: false,
            tx,
            rx,
            settle_until: None,
            settled: false,
        };
        app.refresh_library();
        app
    }

    fn sync_theme(&mut self, ctx: &egui::Context) {
        let is_dark = theme::resolve_is_dark(self.settings.theme_mode, ctx.system_theme());
        let next = theme::build_palette(is_dark, self.settings.bg_color, self.settings.text_color, false);
        if self.applied_palette != Some(next) {
            self.palette = next;
            self.applied_palette = Some(next);
            theme::apply_visuals(ctx, &next);
            self.win_theme_applied = false;
        }
        if !self.win_theme_applied {
            let p = self.palette;
            self.win_theme_applied = crate::sys::apply_window_theme(
                p.is_dark,
                [p.header_bg.r(), p.header_bg.g(), p.header_bg.b()],
                [p.text.r(), p.text.g(), p.text.b()],
            );
        }
    }

    fn toggle_dark_light(&mut self, ctx: &egui::Context) {
        let currently_dark = self.palette.is_dark;
        let next_mode = if currently_dark { ThemeMode::Light } else { ThemeMode::Dark };
        self.settings.theme_mode = next_mode;
        // Nếu người dùng đang dùng màu mặc định của chế độ cũ, chuyển sang mặc định của chế độ mới.
        let (old_bg, old_fg) = default_colors_for(currently_dark);
        let (new_bg, new_fg) = default_colors_for(!currently_dark);
        if self.settings.bg_color == old_bg || self.settings.bg_color == DEFAULT_BG_COLOR || self.settings.bg_color == DEFAULT_LIGHT_BG_COLOR {
            self.settings.bg_color = new_bg;
        }
        if self.settings.text_color == old_fg || self.settings.text_color == DEFAULT_TEXT_COLOR || self.settings.text_color == DEFAULT_LIGHT_TEXT_COLOR {
            self.settings.text_color = new_fg;
        }
        self.sync_theme(ctx);
        self.commit_settings(false, ctx);
    }

    fn set_theme_mode(&mut self, mode: ThemeMode, ctx: &egui::Context) {
        let was_dark = self.palette.is_dark;
        self.settings.theme_mode = mode;
        let will_dark = theme::resolve_is_dark(mode, ctx.system_theme());
        if was_dark != will_dark {
            let (new_bg, new_fg) = default_colors_for(will_dark);
            if !self.palette.custom_bg {
                self.settings.bg_color = new_bg;
            }
            if !self.palette.custom_text {
                self.settings.text_color = new_fg;
            }
        }
        self.sync_theme(ctx);
    }

    fn refresh_library(&mut self) {
        self.lib = paths::list_rwp_files()
            .into_iter()
            .map(|p| {
                let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                let header = worker::read_meta(&p);
                let key = p.to_string_lossy().into_owned();
                let norm_key = worker::normalize_path_key(&p);
                let (short_info, info) = match &header {
                    Ok(h) => (
                        format!("{}×{} · {} · {:.0} FPS", h.width, h.height, h.codec, h.fps),
                        format!("{}×{} · {} · {:.0} FPS · {:.1}s · {}", h.width, h.height, h.codec, h.fps, h.duration, fmt_bytes(size)),
                    ),
                    Err(err) => (err.clone(), err.clone()),
                };
                LibEntry { name: worker::file_label(&p), path: p, header, size, key, norm_key, short_info, info }
            })
            .collect();
        self.cache_bytes = self.lib.iter().map(|e| e.size).sum();
        if let Some(job) = &self.job {
            if let Some(p) = job.progress.lock().ok().and_then(|g| *g) {
                self.cache_bytes += p.bytes_written;
            }
        }
        // Cho phép thử nạp lại thumbnail của các tệp mới hoặc đã cập nhật.
        self.lib_thumb_failed.retain(|k| self.lib.iter().any(|e| &e.key == k));
        let valid_keys: HashSet<&str> = self.lib.iter().map(|e| e.key.as_str()).collect();
        self.thumbs.retain(|k, _| valid_keys.contains(k.as_str()));
        self.thumb_order.retain(|k| valid_keys.contains(k.as_str()));
    }

    fn change_language(&mut self, lang: Lang, ctx: &egui::Context) {
        i18n::set(lang);
        self.settings.language = lang.code().to_string();
        setup_fonts(ctx, lang);
        ctx.request_repaint();
    }

    fn set_notice(&mut self, text: impl Into<String>, error: bool) {
        self.notice = Some((text.into(), error));
    }

    fn switch_tab(&mut self, tab: Tab, ctx: &egui::Context) {
        if self.tab != tab {
            self.flush_dirty_settings(ctx);
            self.recording_hotkey = None;
            self.tab = tab;
            self.viewing = None;
        }
    }

    fn flush_dirty_settings(&mut self, ctx: &egui::Context) {
        if self.settings_dirty {
            self.settings_dirty = false;
            let auto_changed = self.autostart_dirty;
            self.autostart_dirty = false;
            self.commit_settings(auto_changed, ctx);
        }
    }

    fn do_logout(&mut self) {
        online::logout();
        self.user = None;
        self.name_draft = None;
        self.login_code = None;
        self.viewing = None;
        self.stats.mine.clear();
    }

    // ------------------------------------------------------------ thao tác nền

    fn pick_file(&mut self, ctx: &egui::Context) {
        self.picking = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let f = rfd::FileDialog::new()
                .set_title(tr("Chọn video để làm hình nền"))
                .add_filter("Video (MP4, MOV, MKV, WMV...)", &["mp4", "m4v", "mov", "mkv", "wmv", "avi", "webm"])
                .pick_file();
            let _ = tx.send(UiMsg::Picked(f));
            ctx.request_repaint();
        });
    }

    fn pick_submit_file(&mut self, ctx: &egui::Context) {
        if self.picking_submit {
            return;
        }
        self.picking_submit = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let f = rfd::FileDialog::new().add_filter("MP4", &["mp4"]).pick_file();
            let _ = tx.send(UiMsg::PickedSubmit(f));
            ctx.request_repaint();
        });
    }

    /// Chọn một ảnh và đặt làm hình nền màn hình khóa (ảnh tĩnh, API chính thức của Windows).
    fn pick_lock_image(&mut self, ctx: &egui::Context) {
        self.picking_lock = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let f = rfd::FileDialog::new()
                .set_title(tr("Chọn ảnh làm màn hình khóa"))
                .add_filter(tr("Ảnh (PNG, JPG)"), &["png", "jpg", "jpeg"])
                .pick_file();
            let r = f.map(|p| crate::sys::set_lock_screen_image(&p)).unwrap_or_else(|| Ok(String::new()));
            let _ = tx.send(UiMsg::LockImageSet(r));
            ctx.request_repaint();
        });
    }

    fn start_convert(&mut self, input: PathBuf, ctx: &egui::Context) {
        let output = worker::output_path_for(&input);
        let cancel = Arc::new(AtomicBool::new(false));
        let progress: Arc<Mutex<Option<Progress>>> = Arc::new(Mutex::new(None));
        let done = Arc::new(AtomicBool::new(false));
        self.job = Some(ConvJob {
            input_name: input.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            cancel: cancel.clone(),
            progress: progress.clone(),
            done: done.clone(),
            started: Instant::now(),
        });
        self.notice = None;

        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let (mode, max_fps) = (self.convert_mode, self.convert_fps);
        let settings = self.settings.clone().normalized();
        let out_key = output.to_string_lossy().into_owned();
        self.lib_thumb_failed.remove(&out_key);
        std::thread::spawn(move || {
            let ctx2 = ctx.clone();
            let (res, note) = worker::convert(&input, &output, mode, &settings, max_fps, &cancel, move |p| {
                if let Ok(mut g) = progress.lock() {
                    *g = Some(p);
                }
                ctx2.request_repaint();
            });
            if res.is_ok() {
                online::save_thumb(&input, &output);
                ctx.request_repaint();
            }
            done.store(true, Ordering::SeqCst);
            let _ = tx.send(UiMsg::ConvertDone(res, note));
            ctx.request_repaint();
        });
    }

    fn apply(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            let r = worker::apply_wallpaper(&path, &settings).map(|_| path);
            let _ = tx.send(UiMsg::Applied(r));
            let st = worker::get_status().map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Status(st));
            ctx.request_repaint();
        });
    }

    /// "Bỏ áp dụng": dừng hình nền đang chạy và quên nó.
    fn unapply(&mut self, ctx: &egui::Context) {
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = worker::unapply_wallpaper();
            let _ = tx.send(UiMsg::Info(r));
            let st = worker::get_status().map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Status(st));
            ctx.request_repaint();
        });
    }

    /// Thoát rwp-player đang chạy rồi chạy bản nằm cạnh Studio này.
    fn restart_player(&mut self, ctx: &egui::Context) {
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = worker::restart_player().map(|_| tr("Đã chạy lại rwp-player bản nằm cạnh Studio này."));
            let _ = tx.send(UiMsg::Info(r));
            let st = worker::get_status().map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Status(st));
            ctx.request_repaint();
        });
    }

    fn delete_one(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = worker::delete_one(&path);
            let deleted = if r.is_ok() { vec![path] } else { Vec::new() };
            let _ = tx.send(UiMsg::Deleted(deleted, r));
            let st = worker::get_status().map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Status(st));
            ctx.request_repaint();
        });
    }

    fn delete_all(&mut self, ctx: &egui::Context) {
        self.busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (deleted, r) = worker::delete_all();
            let _ = tx.send(UiMsg::Deleted(deleted, r));
            let st = worker::get_status().map_err(|e| e.to_string());
            let _ = tx.send(UiMsg::Status(st));
            ctx.request_repaint();
        });
    }

    /// Lưu settings.json + ghi/xóa khóa Run + báo cho daemon.
    fn commit_settings(&mut self, autostart_changed: bool, ctx: &egui::Context) {
        self.settings = self.settings.clone().normalized();
        // Hình nền có thể vừa được đổi bằng phím tắt (rwp-player ghi file): dùng bản trên đĩa.
        self.settings.current_wallpaper = AppSettings::load().current_wallpaper;
        if let Err(e) = self.settings.save() {
            self.set_notice(trf("Không lưu được cài đặt: {0}", &[e.to_string()]), true);
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        let settings = self.settings.clone();
        std::thread::spawn(move || {
            if autostart_changed {
                if let Err(e) = crate::sys::set_autostart(settings.autostart) {
                    let _ = tx.send(UiMsg::BgError(e));
                }
            }
            if let Err(e) = worker::push_settings(&settings) {
                let _ = tx.send(UiMsg::BgError(e));
            }
            ctx.request_repaint();
        });
    }

    fn evict_lib_thumb(&mut self, key: &str, ctx: &egui::Context) {
        self.thumbs.remove(key);
        self.thumb_order.retain(|k| k != key);
        self.lib_thumb_failed.remove(key);
        if self.hero_for.as_deref().is_some_and(|p| p.to_string_lossy() == key) {
            self.hero_thumb = None;
            self.hero_for = None;
        }
        let sel_id = egui::Id::unique("sel");
        if ctx.data(|d| d.get_temp::<PathBuf>(sel_id)).is_some_and(|p| p.to_string_lossy() == key) {
            ctx.data_mut(|d| d.remove_temp::<PathBuf>(sel_id));
        }
    }

    fn drain_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                UiMsg::Status(s) => self.status = Some(s),
                UiMsg::Update(v) => self.update = v,
                UiMsg::Profile(login, r) => {
                    let no_avatar = matches!(&r, Ok(p) if p.avatar.is_empty());
                    let avatar_bytes = match &r {
                        Ok(p) if !p.avatar.is_empty() => Some(p.avatar.clone()),
                        _ => None,
                    };
                    self.people.insert(login.clone(), Person { data: Some(r), texture: None, no_avatar });
                    if let Some(bytes) = avatar_bytes {
                        self.spawn_avatar_decode(ctx, login, bytes);
                    } else {
                        self.avatar_order.retain(|k| k != &login);
                    }
                }
                UiMsg::AvatarDecoded(login, decoded) => {
                    self.avatar_pending.remove(&login);
                    if let Some(p) = self.people.get_mut(&login) {
                        match decoded {
                            Some(d) => {
                                p.texture = Some(upload_texture(ctx, format!("avatar:{login}"), d));
                                p.no_avatar = false;
                                touch_order(&mut self.avatar_order, &login);
                            }
                            None => {
                                p.texture = None;
                                p.no_avatar = true;
                                self.avatar_order.retain(|k| k != &login);
                            }
                        }
                    }
                }
                UiMsg::Updating(Ok(())) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                UiMsg::Updating(Err(e)) => {
                    self.updating = false;
                    self.set_notice(trf("Không cập nhật được: {0}", &[e]), true);
                }
                UiMsg::LoginCode(code) => {
                    ctx.copy_text(code.clone());
                    crate::sys::open_url("https://github.com/login/device");
                    self.login_code = Some(code);
                }
                UiMsg::LoggedIn(r) => {
                    self.logging_in = false;
                    self.login_code = None;
                    match r {
                        Ok(name) => {
                            self.people.remove(&name);
                            self.avatar_order.retain(|k| k != &name);
                            self.user = Some(name);
                            self.samples = None;
                            self.stats_loaded = false;
                            if matches!(self.notice, Some((_, true))) {
                                self.notice = None;
                            }
                        }
                        Err(e) => self.set_notice(e, true),
                    }
                }
                UiMsg::Samples(r) => {
                    self.samples = Some(r);
                }
                UiMsg::Thumb(url, bytes, decoded) => {
                    self.online_pending.remove(&url);
                    match bytes {
                        Some(b) => {
                            self.insert_online_bytes(&url, b);
                            if let Some(d) = decoded {
                                self.online_thumbs.insert(url.clone(), upload_texture(ctx, format!("sample:{url}"), d));
                                touch_order(&mut self.online_thumb_order, &url);
                            } else {
                                self.online_failed.insert(url);
                            }
                        }
                        None => {
                            self.online_failed.insert(url);
                        }
                    }
                }
                UiMsg::OnlineThumbDecoded(url, decoded) => {
                    self.online_decode_pending.remove(&url);
                    match decoded {
                        Some(d) => {
                            self.online_thumbs.insert(url.clone(), upload_texture(ctx, format!("sample:{url}"), d));
                            touch_order(&mut self.online_thumb_order, &url);
                        }
                        None => {
                            self.online_failed.insert(url.clone());
                            self.online_bytes.remove(&url);
                            self.online_bytes_order.retain(|k| k != &url);
                        }
                    }
                }
                UiMsg::LibThumb(key, decoded) => {
                    self.lib_thumb_pending.remove(&key);
                    match decoded {
                        Some(d) if self.lib.iter().any(|e| e.key == key) => {
                            let tex = upload_texture(ctx, key.clone(), d);
                            self.thumbs.insert(key.clone(), tex);
                            touch_order(&mut self.thumb_order, &key);
                        }
                        _ => {
                            self.lib_thumb_failed.insert(key);
                        }
                    }
                }
                UiMsg::HeroThumb(gen, path, decoded) => {
                    if gen == self.hero_gen && self.hero_for.as_deref() == Some(path.as_path()) {
                        self.hero_thumb = decoded.map(|d| upload_texture(ctx, format!("hero:{}", path.to_string_lossy()), d));
                        if self.hero_thumb.is_some() {
                            self.default_bg = None;
                        }
                    }
                }
                UiMsg::DefaultBg(decoded) => {
                    self.default_bg_loading = false;
                    if self.hero_thumb.is_none() {
                        self.default_bg = decoded.map(|d| upload_texture(ctx, "default_bg".into(), d));
                    }
                }
                UiMsg::Stats(mut stats) => {
                    if let Some(user) = &self.user {
                        if stats.known {
                            online::save_likes(user, &stats.mine);
                        } else {
                            stats.mine.extend(online::load_likes(user));
                        }
                    }
                    for id in &self.liking {
                        if self.stats.mine.contains(id) {
                            stats.mine.insert(id.clone());
                        } else {
                            stats.mine.remove(id);
                        }
                        if let Some(n) = self.stats.likes.get(id) {
                            stats.likes.insert(id.clone(), *n);
                        }
                    }
                    self.stats = stats;
                    self.sort_samples();
                }
                UiMsg::Liked(id, on, r) => {
                    self.liking.remove(&id);
                    match r {
                        Ok(n) => {
                            self.stats.likes.insert(id, n);
                            if let Some(user) = &self.user {
                                online::save_likes(user, &self.stats.mine);
                            }
                        }
                        Err(e) => {
                            self.apply_like(&id, !on);
                            self.account_error(e);
                        }
                    }
                }
                UiMsg::NameSaved(r) => {
                    self.saving_name = false;
                    match r {
                        Ok(name) => {
                            if let Some(login) = self.user.clone() {
                                if name.is_empty() {
                                    self.stats.names.remove(&login);
                                } else {
                                    self.stats.names.insert(login, name);
                                }
                            }
                            self.name_draft = None;
                        }
                        Err(e) => self.account_error(e),
                    }
                }
                UiMsg::Submitted(r) => {
                    self.submitting = false;
                    match r {
                        Ok(()) => self.set_notice(tr("Đã gửi. Video đang chờ duyệt."), false),
                        Err(e) => {
                            if online::is_auth_expired_error(&e) {
                                self.do_logout();
                            }
                            self.set_notice(e, true);
                        }
                    }
                }
                UiMsg::Downloaded(r) => {
                    self.downloading = false;
                    match r {
                        Ok(video) if self.job.is_none() => {
                            self.switch_tab(Tab::Library, ctx);
                            self.start_convert(video, ctx);
                        }
                        Ok(_) => {}
                        Err(e) => self.set_notice(e, true),
                    }
                }
                UiMsg::Picked(f) => {
                    self.picking = false;
                    if let Some(p) = f {
                        self.start_convert(p, ctx);
                    }
                }
                UiMsg::PickedSubmit(f) => {
                    self.picking_submit = false;
                    if let Some(path) = f {
                        let name = path.file_stem().map(|s| s.to_string_lossy().chars().take(60).collect()).unwrap_or_default();
                        self.submit_draft = Some((path, name));
                    }
                }
                UiMsg::ConvertDone(res, note) => {
                    self.job = None;
                    match res {
                        Ok(s) => {
                            let mut text = trf(
                                "Đã chuyển đổi xong ({0}): {1} khung, {2} FPS, {3}",
                                &[
                                    s.format,
                                    s.summary.frame_count.to_string(),
                                    s.summary.fps.to_string(),
                                    fmt_bytes(s.summary.bytes),
                                ],
                            );
                            if let Some(n) = note {
                                text = format!("{n} {text}");
                            }
                            self.set_notice(text, false);
                        }
                        Err(CompileError::Cancelled) => self.set_notice(tr("Đã hủy chuyển đổi và xóa tệp dở dang."), false),
                        Err(e) => self.set_notice(e.to_string(), true),
                    }
                    self.refresh_library();
                }
                UiMsg::Applied(r) => {
                    self.busy = false;
                    match r {
                        Ok(p) => {
                            self.settings.current_wallpaper = Some(p.to_string_lossy().into_owned());
                            self.set_notice(trf("Đã áp dụng: {0}", &[worker::file_label(&p)]), false);
                        }
                        Err(e) => self.set_notice(trf("Không áp dụng được: {0}", &[e]), true),
                    }
                }
                UiMsg::Deleted(deleted_paths, r) => {
                    self.busy = false;
                    for p in deleted_paths {
                        let key = p.to_string_lossy().into_owned();
                        self.evict_lib_thumb(&key, ctx);
                    }
                    match r {
                        Ok(t) => self.set_notice(t, false),
                        Err(e) => self.set_notice(e, true),
                    }
                    self.settings.current_wallpaper = AppSettings::load().current_wallpaper;
                    self.refresh_library();
                }
                UiMsg::LockImageSet(r) => {
                    self.picking_lock = false;
                    match r {
                        Ok(t) if t.is_empty() => {}
                        Ok(t) => self.set_notice(t, false),
                        Err(e) => self.set_notice(e, true),
                    }
                }
                UiMsg::Info(r) => {
                    self.busy = false;
                    match r {
                        Ok(t) => self.set_notice(t, false),
                        Err(e) => self.set_notice(e, true),
                    }
                    // Chỉ cập nhật trạng thái từ đĩa mà không ghi đè theme/ngôn ngữ chưa lưu.
                    self.settings.current_wallpaper = AppSettings::load().current_wallpaper;
                    self.refresh_library();
                }
                UiMsg::BgError(e) => {
                    self.set_notice(e, true);
                }
            }
        }
    }

    fn insert_online_bytes(&mut self, url: &str, bytes: Vec<u8>) {
        self.online_bytes.insert(url.to_owned(), bytes);
        touch_order(&mut self.online_bytes_order, url);
        while self.online_bytes_order.len() > MAX_ONLINE_BYTES {
            let Some(pos) = self.online_bytes_order.iter().position(|k| !self.online_thumbs.contains_key(k)) else {
                break;
            };
            let old = self.online_bytes_order.remove(pos);
            self.online_bytes.remove(&old);
        }
    }

    fn spawn_avatar_decode(&mut self, ctx: &egui::Context, login: String, bytes: Vec<u8>) {
        if self.avatar_pending.contains(&login) {
            return;
        }
        self.avatar_pending.insert(login.clone());
        self.spawn(ctx, move |tx, _| {
            let decoded = decode_image_bytes(&bytes, AVATAR_MAX, AVATAR_MAX);
            let _ = tx.send(UiMsg::AvatarDecoded(login, decoded));
        });
    }

    // ------------------------------------------------------------ mạng

    fn spawn(&self, ctx: &egui::Context, work: impl FnOnce(Sender<UiMsg>, egui::Context) + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            work(tx, ctx.clone());
            ctx.request_repaint();
        });
    }

    fn start_login(&mut self, ctx: &egui::Context) {
        if self.logging_in {
            return;
        }
        self.logging_in = true;
        self.login_code = Some("…".into());
        self.spawn(ctx, |tx, ctx| {
            let show = tx.clone();
            let r = online::login(move |code| {
                let _ = show.send(UiMsg::LoginCode(code));
                ctx.request_repaint();
            });
            let _ = tx.send(UiMsg::LoggedIn(r));
        });
    }

    fn ui_notice(&mut self, ui: &mut egui::Ui) {
        let Some((text, is_err)) = self.notice.clone() else { return };
        let p = &self.palette;
        let accent = if is_err { p.danger } else { p.success };
        let bg = if p.is_dark {
            if is_err { Color32::from_rgba_unmultiplied(46, 20, 24, 238) } else { Color32::from_rgba_unmultiplied(16, 44, 32, 238) }
        } else if is_err {
            Color32::from_rgba_unmultiplied(254, 240, 240, 248)
        } else {
            Color32::from_rgba_unmultiplied(236, 252, 242, 248)
        };
        egui::Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, accent.gamma_multiply(0.6)))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(accent, text);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if dismiss_button(ui, p).clicked() {
                            self.notice = None;
                        }
                    });
                });
            });
        ui.add_space(8.0);
    }

    /// Cụm tab; trả về bề rộng thực tế.
    fn ui_tabs(&mut self, ui: &mut egui::Ui) -> f32 {
        let ctx = ui.ctx().clone();
        let p = &self.palette;
        let mut clicked_tab: Option<Tab> = None;
        let resp = egui::Frame::new()
            .fill(p.tab_track)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(18.0)
            .inner_margin(3.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (tab, name) in [
                        (Tab::Library, tr("Thư viện")),
                        (Tab::Samples, tr("Mẫu")),
                        (Tab::Profile, tr("Hồ sơ")),
                        (Tab::Settings, tr("Cài đặt")),
                    ] {
                        let on = self.tab == tab;
                        let text = RichText::new(name).strong().color(if on { p.accent_fg } else { p.tab_inactive_fg });
                        let button = egui::Button::new(text)
                            .fill(if on { p.accent } else { Color32::TRANSPARENT })
                            .stroke(Stroke::NONE)
                            .corner_radius(14.0)
                            .min_size(egui::vec2(78.0, 28.0));
                        if ui.add(button).clicked() {
                            clicked_tab = Some(tab);
                        }
                    }
                })
            });
        if let Some(t) = clicked_tab {
            self.switch_tab(t, &ctx);
        }
        resp.response.rect.width()
    }

    fn ui_account(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette;
        if let Some(v) = self.update.clone() {
            let idle = self.job.is_none() && !self.updating;
            let label = if self.updating { tr("Đang cập nhật…") } else { trf("Cập nhật {0}", &[v]) };
            if ui.add_enabled(idle, theme::apply_button(&p, &label, false)).clicked() {
                self.updating = true;
                self.spawn(&ctx, |tx, _| {
                    let _ = tx.send(UiMsg::Updating(online::install_update()));
                });
            }
        }
        if let Some(name) = self.user.clone() {
            let short = if name.chars().count() > 14 {
                let s: String = name.chars().take(13).collect();
                format!("{s}…")
            } else {
                name.clone()
            };
            ui.menu_button(short, |ui| {
                ui.label(RichText::new(format!("@{name}")).small().color(p.text_muted));
                ui.separator();
                if ui.button(tr("Hồ sơ")).clicked() {
                    self.switch_tab(Tab::Profile, &ctx);
                    ui.close();
                }
                if ui.button(tr("Đăng xuất")).clicked() {
                    self.do_logout();
                    ui.close();
                }
            })
            .response
            .on_hover_text(format!("GitHub: {name}"));
        } else {
            let missing_id = online::CLIENT_ID.is_none_or(|s| s.is_empty());
            let mut resp = ui.add_enabled(!self.logging_in, egui::Button::new(tr("Đăng nhập GitHub")));
            if missing_id {
                resp = resp.on_hover_text("SKY_GH_CLIENT_ID is not set in this build");
            }
            if resp.clicked() {
                self.start_login(&ctx);
            }
        }
    }

    fn want_person(&mut self, ctx: &egui::Context, login: &str) {
        let valid = !login.is_empty() && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !valid || self.people.contains_key(login) {
            return;
        }
        self.people.insert(login.to_owned(), Person::default());
        let who = login.to_owned();
        self.spawn(ctx, move |tx, _| {
            let r = online::profile(&who);
            let _ = tx.send(UiMsg::Profile(who, r));
        });
    }

    fn display_name_str<'a>(&'a self, login: &'a str) -> &'a str {
        if let Some(n) = self.stats.names.get(login) {
            if !n.is_empty() {
                return n.as_str();
            }
        }
        match self.people.get(login).and_then(|p| p.data.as_ref()) {
            Some(Ok(p)) if !p.name.is_empty() => p.name.as_str(),
            _ => login,
        }
    }

    fn sort_samples(&mut self) {
        let st = &self.stats;
        if let Some(Ok(list)) = &mut self.samples {
            list.sort_by_key(|s| {
                let id = online::sample_id(&s.url);
                std::cmp::Reverse(st.likes.get(id).copied().unwrap_or(0) + st.downloads.get(id).copied().unwrap_or(0))
            });
        }
    }

    fn apply_like(&mut self, id: &str, on: bool) {
        let changed = if on { self.stats.mine.insert(id.to_owned()) } else { self.stats.mine.remove(id) };
        if changed {
            let n = self.stats.likes.entry(id.to_owned()).or_default();
            *n = if on { *n + 1 } else { n.saturating_sub(1) };
        }
    }

    fn account_error(&mut self, e: String) {
        if online::is_auth_expired_error(&e) || !online::has_token() {
            self.do_logout();
        }
        self.set_notice(e, true);
    }

    /// Một hàng bấm được: avatar, tên và @id của người đăng (tự co theo bề ngang thẻ).
    fn person_row(&self, ui: &mut egui::Ui, login: &str) -> egui::Response {
        let p = &self.palette;
        let width = ui.available_width().max(120.0);
        let (r, resp) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::click());
        let avatar = egui::Rect::from_min_size(r.min + egui::vec2(0.0, 2.0), egui::vec2(32.0, 32.0));
        paint_avatar(ui, avatar, self.people.get(login).and_then(|x| x.texture.as_ref()), login, p);
        let text = ui.painter().with_clip_rect(r);
        let x = avatar.right() + 8.0;
        text.text(egui::pos2(x, r.top() + 11.0), egui::Align2::LEFT_CENTER, self.display_name_str(login), egui::FontId::proportional(13.5), p.text);
        text.text(egui::pos2(x, r.top() + 26.0), egui::Align2::LEFT_CENTER, format!("@{login}"), egui::FontId::proportional(11.5), p.text_muted);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    fn ui_profile(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.ui_notice(ui);
        let Some(login) = self.user.clone() else {
            theme::card_frame(&self.palette, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(tr("Đăng nhập để xem hồ sơ."));
                ui.add_space(4.0);
                if ui.add_enabled(!self.logging_in, theme::apply_button(&self.palette, &tr("Đăng nhập GitHub"), false)).clicked() {
                    self.start_login(&ctx);
                }
            });
            return;
        };
        self.want_person(&ctx, &login);
        if !self.stats_loaded {
            self.stats_loaded = true;
            self.spawn(&ctx, |tx, _| {
                let _ = tx.send(UiMsg::Stats(online::stats()));
            });
        }
        let mut save_name = None;
        let texture = self.use_avatar(&ctx, &login);
        let keep = [login.clone()];
        self.evict_avatars(&keep);
        let profile_err = self.people.get(&login).and_then(|p| match &p.data {
            Some(Err(e)) => Some(e.clone()),
            _ => None,
        });
        let mut my_samples = false;
        let mut sign_out = false;
        let mut reload = false;
        let p = self.palette;
        theme::card_frame(&p, false).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(72.0, 72.0), egui::Sense::hover());
                paint_avatar(ui, r, texture.as_ref(), &login, &p);
                ui.vertical(|ui| {
                    ui.label(RichText::new(self.display_name_str(&login)).strong().size(18.0));
                    ui.label(RichText::new(format!("@{login}")).color(p.text_muted));
                    if ui.link(tr("Mở trang GitHub")).clicked() {
                        crate::sys::open_url(&format!("https://github.com/{login}"));
                    }
                });
            });
            if let Some(e) = &profile_err {
                ui.colored_label(p.danger, trf("Không tải được hồ sơ: {0}", &[e.clone()]));
                reload = ui.button(tr("Thử lại")).clicked();
            }
            ui.separator();
            ui.label(NAME_LABEL[i18n::get() as usize]);
            ui.horizontal(|ui| {
                let mut text = self.name_draft.clone().unwrap_or_else(|| self.display_name_str(&login).to_owned());
                if ui.add(egui::TextEdit::singleline(&mut text).char_limit(40).desired_width(260.0)).changed() {
                    self.name_draft = Some(text.clone());
                }
                let ready = !self.saving_name && self.name_draft.is_some();
                if ui.add_enabled(ready, egui::Button::new(SAVE_LABEL[i18n::get() as usize])).clicked() {
                    save_name = Some(text.trim().to_owned());
                }
            });
            ui.separator();
            ui.label(trf("Hình nền trong thư viện: {0}", &[self.lib.len().to_string()]));
            ui.horizontal(|ui| {
                my_samples = ui.button(tr("Mẫu")).clicked();
                sign_out = ui.add(theme::soft_danger_button(&p, &tr("Đăng xuất"))).clicked();
            });
        });
        if let Some(name) = save_name {
            self.saving_name = true;
            self.notice = None;
            self.spawn(&ctx, move |tx, _| {
                let _ = tx.send(UiMsg::NameSaved(online::set_name(&name)));
            });
        }
        if reload {
            self.people.remove(&login);
            self.avatar_order.retain(|k| k != &login);
        }
        if my_samples {
            self.viewing = Some(login);
            self.tab = Tab::Samples;
        }
        if sign_out {
            self.do_logout();
        }
    }

    fn start_submit(&mut self, ctx: &egui::Context) {
        if online::terms_accepted().is_none() {
            self.terms = Some([false; 3]);
        } else if self.user.is_none() || !online::has_token() {
            self.set_notice(tr("Đăng nhập GitHub xong, hãy bấm gửi lại."), false);
            self.start_login(ctx);
        } else {
            self.pick_submit_file(ctx);
        }
    }

    /// Cửa sổ đặt tên trước khi gửi (điền sẵn tên tệp).
    fn ui_submit_name(&mut self, ctx: &egui::Context) {
        let Some((path, mut name)) = self.submit_draft.take() else { return };
        let (mut send, mut cancel) = (false, false);
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new(tr("Gửi video của bạn"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(tr("Tên video"));
                let edit = ui.add(egui::TextEdit::singleline(&mut name).char_limit(60).desired_width(320.0));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    send = ui.add_enabled(ok, theme::apply_button(&self.palette, &tr("Gửi"), false)).clicked() || (enter && ok);
                    cancel = ui.button(tr("Hủy")).clicked() || esc;
                });
            });
        if send {
            self.submitting = true;
            self.set_notice(tr("Đang gửi video…"), false);
            self.spawn(ctx, move |tx, _| {
                let _ = tx.send(UiMsg::Submitted(online::submit(&path, &name)));
            });
        } else if !cancel {
            self.submit_draft = Some((path, name));
        }
    }

    fn ui_terms(&mut self, ctx: &egui::Context) {
        let Some(mut boxes) = self.terms else { return };
        let (mut agree, mut cancel) = (false, false);
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Window::new(tr("Điều khoản gửi video"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.checkbox(&mut boxes[0], tr("Tôi sở hữu video này hoặc được phép chia sẻ công khai."));
                ui.checkbox(&mut boxes[1], tr("Video không có nội dung khiêu dâm, bạo lực, thù ghét, hay người thật chưa đồng ý."));
                ui.checkbox(&mut boxes[2], tr("Tôi chịu trách nhiệm về video. Tên GitHub của tôi và video sẽ công khai khi được duyệt."));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    agree = ui.add_enabled(boxes.iter().all(|b| *b), theme::apply_button(&self.palette, &tr("Đồng ý"), false)).clicked();
                    cancel = ui.button(tr("Hủy")).clicked() || esc;
                });
            });
        self.terms = Some(boxes);
        if cancel {
            self.terms = None;
        }
        if agree {
            online::accept_terms();
            self.terms = None;
            self.start_submit(ctx);
        }
    }

    fn ui_samples(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.ui_notice(ui);
        let p = self.palette;
        let search_id = egui::Id::unique("samples_search_input");
        let modal_open = self.terms.is_some() || self.submit_draft.is_some() || self.login_code.is_some();
        if !modal_open {
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
                ctx.memory_mut(|m| m.request_focus(search_id));
            }
            if !self.sample_search.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.sample_search.clear();
                ctx.memory_mut(|m| m.surrender_focus(search_id));
            }
        }
        let mut send = false;
        ui.horizontal_wrapped(|ui| {
            let search_w = (ui.available_width() * 0.34).clamp(180.0, 320.0);
            egui::Frame::new()
                .fill(p.field)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(10, 0))
                .show(ui, |ui| {
                    ui.set_height(28.0);
                    ui.spacing_mut().interact_size.y = 28.0;
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.horizontal_centered(|ui| {
                        let (icon_r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        theme::paint_window_icon(ui.painter(), icon_r, WindowIcon::Search, p.text_muted);
                        let edit = egui::TextEdit::singleline(&mut self.sample_search)
                            .id(search_id)
                            .frame(egui::Frame::NONE)
                            .align(egui::Align2::LEFT_CENTER)
                            .min_size(egui::vec2(search_w, 28.0))
                            .hint_text(tr("Tìm mẫu theo tên hoặc tác giả…"))
                            .desired_width(search_w);
                        ui.add(edit);
                        if !self.sample_search.is_empty() {
                            let (xr, xresp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                            if xresp.hovered() {
                                ui.painter().rect_filled(xr, 5.0, p.window_btn_hover);
                            }
                            theme::paint_window_icon(ui.painter(), xr, WindowIcon::Dismiss, p.text_muted);
                            if xresp.on_hover_text(tr("Xóa tìm kiếm")).clicked() {
                                self.sample_search.clear();
                                ctx.memory_mut(|m| m.request_focus(search_id));
                            }
                        }
                    });
                });
            egui::ComboBox::from_id_salt("sample_sort")
                .selected_text(self.sample_sort.label())
                .width(136.0)
                .show_ui(ui, |ui| {
                    for opt in [SampleSort::Popular, SampleSort::Downloads, SampleSort::Likes, SampleSort::Name] {
                        ui.selectable_value(&mut self.sample_sort, opt, opt.label());
                    }
                });
            if ui.button(tr("Tải lại danh sách")).clicked() {
                self.samples = None;
                self.online_failed.clear();
            }
            send = ui.add_enabled(!self.submitting && !self.picking_submit, theme::apply_button(&p, &tr("Gửi video của bạn"), false)).clicked();
            if self.submitting || self.picking_submit {
                ui.spinner();
            }
        });
        ui.add_space(8.0);
        if send {
            self.start_submit(&ctx);
        }
        let list = match self.samples.take() {
            Some(Ok(list)) => list,
            Some(Err(e)) => {
                ui.colored_label(p.danger, trf("Không tải được danh sách: {0}", &[e.clone()]));
                self.samples = Some(Err(e));
                return;
            }
            None => {
                self.samples = Some(Ok(Vec::new()));
                self.stats_loaded = true;
                self.spawn(&ctx, |tx, ctx| {
                    let _ = tx.send(UiMsg::Samples(online::samples()));
                    ctx.request_repaint();
                    let _ = tx.send(UiMsg::Stats(online::stats()));
                });
                return;
            }
        };

        let tokens = tokenize_query(&self.sample_search);
        let mut near_thumbs: Vec<String> = Vec::new();
        let mut decode_online: Vec<(String, Vec<u8>)> = Vec::new();
        let mut visible_people: Vec<String> = Vec::new();
        let mut preview_back = false;
        let mut clear_search = false;
        {
            let scoped: Vec<&Sample> = match &self.viewing {
                Some(who) => list.iter().filter(|s| s.author.eq_ignore_ascii_case(who)).collect(),
                None => list.iter().collect(),
            };
            let scope_total = scoped.len();
            let mut shown: Vec<&Sample> = scoped
                .into_iter()
                .filter(|s| sample_matches(s, self.display_name_str(&s.author), &tokens))
                .collect();
            sort_sample_refs(&mut shown, &self.stats, self.sample_sort);

            if let Some(who) = self.viewing.clone() {
                self.want_person(&ctx, &who);
                let texture = self.use_avatar(&ctx, &who);
                visible_people.push(who.clone());
                let name = self.display_name_str(&who).to_owned();
                let mut back = false;
                theme::card_frame(&p, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        back = ui.button(format!("← {}", tr("Mẫu"))).clicked();
                        let (r, _) = ui.allocate_exact_size(egui::vec2(72.0, 72.0), egui::Sense::hover());
                        paint_avatar(ui, r, texture.as_ref(), &who, &p);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&name).strong().size(18.0));
                            ui.label(RichText::new(format!("@{who} · {}: {}", tr("Mẫu"), scope_total)).color(p.text_muted));
                            if ui.link(tr("Mở trang GitHub")).clicked() {
                                crate::sys::open_url(&format!("https://github.com/{who}"));
                            }
                        });
                    });
                });
                ui.add_space(8.0);
                if back {
                    preview_back = true;
                }
            }
            if !tokens.is_empty() && scope_total > 0 {
                ui.label(
                    RichText::new(trf("Hiển thị {0} / {1} mẫu", &[shown.len().to_string(), scope_total.to_string()]))
                        .small()
                        .color(p.text_muted),
                );
                ui.add_space(4.0);
            }
            if shown.is_empty() {
                if scope_total > 0 {
                    theme::card_frame(&p, false).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr("Không tìm thấy mẫu phù hợp.")).color(p.text_muted));
                            if ui.button(tr("Xóa tìm kiếm")).clicked() {
                                clear_search = true;
                            }
                        });
                    });
                } else {
                    ui.label(RichText::new(tr("Chưa có video mẫu.")).color(p.text_muted));
                }
            }
            let busy = self.downloading || self.job.is_some();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let gap = 12.0;
                let avail = ui.available_width();
                let cols = ((avail + gap) / (250.0 + gap)).floor().max(1.0) as usize;
                let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                let inner_w = (card_w - 30.0).max(160.0);
                let size = egui::vec2(inner_w, (inner_w * 9.0 / 16.0).floor());
                ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                let clip = ui.clip_rect();
                for row in shown.chunks(cols) {
                    ui.horizontal(|ui| {
                        for s in row {
                            theme::card_frame(&p, false).show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
                                    ui.set_width(inner_w);
                                    let (thumb_rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                                    let has_thumb = s.thumb.starts_with("https://github.com/")
                                        || s.thumb.starts_with("https://raw.githubusercontent.com/");
                                    let near = has_thumb && thumb_rect.expand2(egui::vec2(40.0, 160.0)).intersects(clip);
                                    if near {
                                        near_thumbs.push(s.thumb.clone());
                                    }
                                    match self.online_thumbs.get(&s.thumb) {
                                        Some(t) if near => {
                                            let uv = cover_uv(t.resolution_vec2(), size);
                                            egui::Image::new(t).uv(uv).corner_radius(10.0).paint_at(ui, thumb_rect);
                                        }
                                        _ => {
                                            ui.painter().rect_filled(thumb_rect, 10.0, p.card_thumb_bg);
                                        }
                                    }
                                    ui.add(egui::Label::new(RichText::new(&s.name).strong()).truncate());
                                    if s.author.is_empty() {
                                        ui.label(RichText::new(&s.license).small().color(p.text_muted));
                                    } else {
                                        if near {
                                            self.want_person(&ctx, &s.author);
                                            self.use_avatar(&ctx, &s.author);
                                            visible_people.push(s.author.clone());
                                        }
                                        if self.person_row(ui, &s.author).clicked() {
                                            self.viewing = Some(s.author.clone());
                                        }
                                    }
                                    let id = online::sample_id(&s.url);
                                    ui.horizontal_wrapped(|ui| {
                                        let mine = self.user.is_some() && self.stats.mine.contains(id);
                                        let color = if mine { p.like_active } else { p.text_muted };
                                        let heart = RichText::new(format!("♥ {}", self.stats.likes.get(id).copied().unwrap_or(0))).color(color);
                                        if ui.add_enabled(!self.liking.contains(id), egui::Button::new(heart)).clicked() {
                                            if self.user.is_none() || !online::has_token() {
                                                self.start_login(&ctx);
                                            } else {
                                                let (id, on) = (id.to_owned(), !mine);
                                                self.apply_like(&id, on);
                                                self.liking.insert(id.clone());
                                                self.spawn(&ctx, move |tx, _| {
                                                    let r = online::set_like(&id, on);
                                                    let _ = tx.send(UiMsg::Liked(id, on, r));
                                                });
                                            }
                                        }
                                        ui.label(RichText::new(format!("↓ {}", self.stats.downloads.get(id).copied().unwrap_or(0))).color(p.text_muted));
                                        if ui.add_enabled(!busy, theme::apply_button(&p, &tr("Thêm"), false)).clicked() {
                                            if self.user.is_none() || !online::has_token() {
                                                self.set_notice(tr("Hãy đăng nhập GitHub để thêm video mẫu."), false);
                                                self.start_login(&ctx);
                                            } else {
                                                self.downloading = true;
                                                let sample = (**s).clone();
                                                self.spawn(&ctx, move |tx, _| {
                                                    let _ = tx.send(UiMsg::Downloaded(online::download_sample(&sample)));
                                                });
                                            }
                                        }
                                    });
                                });
                            });
                        }
                    });
                }
            });
        }
        if clear_search {
            self.sample_search.clear();
            ctx.memory_mut(|m| m.request_focus(search_id));
        }
        if preview_back {
            self.viewing = None;
        }
        if self.downloading {
            ui.label(tr("Đang tải…"));
        }

        let mut near: Vec<String> = Vec::new();
        let mut fetch_thumbs: Vec<String> = Vec::new();
        let inflight_room = MAX_INFLIGHT_THUMBS.saturating_sub(self.online_pending.len());
        for url in near_thumbs {
            if near.iter().any(|u| u == &url) {
                continue;
            }
            near.push(url.clone());
            if !self.online_thumbs.contains_key(&url) && !self.online_failed.contains(&url) {
                if let Some(bytes) = self.online_bytes.get(&url).cloned() {
                    if self.online_decode_pending.insert(url.clone()) {
                        decode_online.push((url, bytes));
                    }
                } else if fetch_thumbs.len() < inflight_room && self.online_pending.insert(url.clone()) {
                    fetch_thumbs.push(url);
                }
            }
        }
        for url in &near {
            if self.online_thumbs.contains_key(url) {
                touch_order(&mut self.online_thumb_order, url);
            }
        }
        while self.online_thumb_order.len() > MAX_ONLINE_THUMBS {
            let Some(pos) = self.online_thumb_order.iter().position(|k| !near.iter().any(|v| v == k)) else { break };
            let old = self.online_thumb_order.remove(pos);
            self.online_thumbs.remove(&old);
        }
        self.evict_avatars(&visible_people);

        if !decode_online.is_empty() {
            self.spawn(&ctx, move |tx, ctx| {
                for (url, bytes) in decode_online {
                    let decoded = decode_image_bytes(&bytes, THUMB_MAX_W, THUMB_MAX_H);
                    if tx.send(UiMsg::OnlineThumbDecoded(url, decoded)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        if !fetch_thumbs.is_empty() {
            self.spawn(&ctx, move |tx, ctx| {
                for url in fetch_thumbs {
                    let bytes = online::image_bytes(&url);
                    let decoded = bytes.as_deref().and_then(|b| decode_image_bytes(b, THUMB_MAX_W, THUMB_MAX_H));
                    if tx.send(UiMsg::Thumb(url, bytes, decoded)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }

        self.samples = Some(Ok(list));
    }

    // ------------------------------------------------------------ vẽ giao diện

    fn status_text(&self) -> (String, Color32) {
        let p = &self.palette;
        match &self.status {
            None => (tr("Đang kết nối tới rwp-player…"), p.text_muted),
            Some(Err(e)) => (format!("rwp-player: {e}"), p.warning),
            Some(Ok(s)) if s.state == PlayerState::Idle && !s.error.is_empty() => {
                (trf("Không phát được: {0}", &[s.error.clone()]), p.danger)
            }
            Some(Ok(s)) => {
                let ram = format!("RAM rwp-player: {}", fmt_bytes(s.ram_bytes));
                let (t, c) = match s.state {
                    PlayerState::Idle => (tr("Chưa phát hình nền"), p.text_muted),
                    PlayerState::Playing => (
                        if s.codec.is_empty() {
                            trf("Đang phát (khung {0}/{1})", &[s.frame.to_string(), s.frame_count.to_string()])
                        } else {
                            trf("Đang phát {0} (khung {1}/{2})", &[s.codec.clone(), s.frame.to_string(), s.frame_count.to_string()])
                        },
                        p.success,
                    ),
                    PlayerState::ManualPause => (tr("Đã tạm dừng (từ khay hệ thống)"), p.warning),
                    PlayerState::HardPause(r) => (
                        trf(
                            "Hard Pause – {0} (đã nhả GPU và tệp)",
                            &[tr(match r {
                                PauseReason::Fullscreen => "có ứng dụng toàn màn hình",
                                PauseReason::Maximized => "có cửa sổ đang phóng to",
                                PauseReason::Battery => "đang dùng pin",
                            })],
                        ),
                        p.warning,
                    ),
                };
                (format!("{t}   •   {ram}"), c)
            }
        }
    }

    /// Video đang được chọn để xem ở ảnh lớn.
    fn selected_path(&self, ctx: &egui::Context) -> Option<PathBuf> {
        let picked: Option<PathBuf> = ctx.data(|d| d.get_temp(egui::Id::unique("sel")));
        let live = self.status.as_ref().and_then(|s| s.as_ref().ok()).and_then(|s| s.wallpaper.clone()).map(PathBuf::from);
        let saved = self.settings.current_wallpaper.clone().map(PathBuf::from);
        [picked, live, saved]
            .into_iter()
            .flatten()
            .filter(|p| !p.as_os_str().is_empty())
            .find_map(|p| {
                let k = worker::normalize_path_key(&p);
                self.lib.iter().find(|e| e.norm_key == k).map(|e| e.path.clone())
            })
            .or_else(|| self.lib.first().map(|e| e.path.clone()))
    }

    fn paint_backdrop(&mut self, ui: &egui::Ui) {
        let rect = ui.max_rect();
        let p = self.palette;
        ui.painter().rect_filled(rect, 0.0, p.bg);
        if !matches!(self.tab, Tab::Library) {
            return;
        }
        if self.hero_thumb.is_none() && self.default_bg.is_none() && !self.default_bg_loading {
            self.default_bg_loading = true;
            let tx = self.tx.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let decoded = decode_image_bytes(DEFAULT_BG, HERO_MAX_W, HERO_MAX_H);
                let _ = tx.send(UiMsg::DefaultBg(decoded));
                ctx.request_repaint();
            });
        }
        let sel = self.selected_path(ui.ctx());
        if self.hero_for != sel {
            self.hero_for = sel.clone();
            self.hero_thumb = None;
            self.hero_gen = self.hero_gen.wrapping_add(1);
            if let Some(path) = sel {
                let gen = self.hero_gen;
                let tx = self.tx.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let decoded = decode_image_path(&path.with_extension("jpg"), HERO_MAX_W, HERO_MAX_H);
                    let _ = tx.send(UiMsg::HeroThumb(gen, path, decoded));
                    ctx.request_repaint();
                });
            }
        }
        let Some(t) = self.hero_thumb.as_ref().or(self.default_bg.as_ref()) else { return };
        let hero_h = (rect.height() * 0.56).min(380.0);
        let hero = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), hero_h));
        let uv = cover_uv(t.resolution_vec2(), hero.size());
        let top_tint = if p.is_dark { Color32::from_gray(200) } else { Color32::from_gray(235) };
        let mid_tint = if p.is_dark { Color32::from_gray(155) } else { Color32::from_gray(185) };
        let mid = hero.top() + hero.height() * 0.40;
        let split = uv.top() + uv.height() * 0.40;
        let mut img = egui::Mesh::with_texture(t.id());
        for (y, v, c) in [(hero.top(), uv.top(), top_tint), (mid, split, mid_tint), (hero.bottom(), uv.bottom(), Color32::TRANSPARENT)] {
            for (x, u) in [(hero.left(), uv.left()), (hero.right(), uv.right())] {
                img.vertices.push(egui::epaint::Vertex { pos: egui::pos2(x, y), uv: egui::pos2(u, v), color: c });
            }
        }
        for row in [0, 2] {
            img.add_triangle(row, row + 1, row + 3);
            img.add_triangle(row, row + 3, row + 2);
        }
        ui.painter().add(img);

        // Lớp phủ mờ bên trái để chữ hero rõ; mép dưới tan dần về trong suốt để không tạo vệt cắt ngang.
        let mut m = egui::Mesh::default();
        let scrim_left = egui::Rect::from_min_max(hero.left_top(), egui::pos2(hero.left() + hero.width() * 0.72, hero.bottom()));
        for (pos, col) in [
            (scrim_left.left_top(), p.hero_scrim),
            (scrim_left.right_top(), Color32::TRANSPARENT),
            (scrim_left.right_bottom(), Color32::TRANSPARENT),
            (scrim_left.left_bottom(), Color32::TRANSPARENT),
        ] {
            m.colored_vertex(pos, col);
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        ui.painter().add(m);
    }

    fn touch_lib_thumb(&mut self, key: &str) {
        touch_order(&mut self.thumb_order, key);
    }

    fn use_avatar(&mut self, ctx: &egui::Context, login: &str) -> Option<egui::TextureHandle> {
        let (texture, no_avatar) = match self.people.get(login) {
            Some(p) => (p.texture.clone(), p.no_avatar),
            None => return None,
        };
        if texture.is_none() && !no_avatar && !self.avatar_pending.contains(login) {
            let bytes = match self.people.get(login).and_then(|p| p.data.as_ref()) {
                Some(Ok(p)) if !p.avatar.is_empty() => Some(p.avatar.clone()),
                Some(_) => None,
                None => return None,
            };
            if let Some(b) = bytes {
                self.spawn_avatar_decode(ctx, login.to_owned(), b);
            } else if let Some(p) = self.people.get_mut(login) {
                p.no_avatar = true;
            }
        }
        if texture.is_some() {
            touch_order(&mut self.avatar_order, login);
        }
        texture
    }

    fn evict_avatars(&mut self, keep: &[String]) {
        while self.avatar_order.len() > MAX_AVATARS {
            let Some(pos) = self.avatar_order.iter().position(|k| !keep.iter().any(|v| v == k)) else { break };
            let old = self.avatar_order.remove(pos);
            if let Some(p) = self.people.get_mut(&old) {
                p.texture = None;
            }
        }
    }

    fn evict_lib_thumbs(&mut self, keep: &[String]) {
        while self.thumb_order.len() > MAX_LIB_THUMBS {
            let Some(pos) = self.thumb_order.iter().position(|k| !keep.iter().any(|v| v == k)) else { break };
            let old = self.thumb_order.remove(pos);
            self.thumbs.remove(&old);
        }
    }

    fn ui_library(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette;
        let converting = self.job.is_some();

        // Khung tiến trình chuyển đổi
        let mut cancel_clicked = false;
        if let Some(job) = &self.job {
            theme::card_frame(&p, true).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(trf("Đang chuyển đổi: {0}", &[job.input_name.clone()])).strong());
                let prog = job.progress.lock().ok().and_then(|g| *g);
                match prog {
                    Some(pr) => {
                        ui.add(
                            egui::ProgressBar::new((pr.progress_percent / 100.0).clamp(0.0, 1.0))
                                .text(format!("{:.1}%", pr.progress_percent))
                                .desired_height(20.0),
                        );
                        let total = if pr.estimated_total_frames > 0 {
                            pr.estimated_total_frames.to_string()
                        } else {
                            "?".into()
                        };
                        ui.label(trf(
                            "Khung đã xử lý: {0} / ~{1}   •   Dung lượng: {2} / ~{3}   •   {4} giây",
                            &[
                                pr.current_frame.to_string(),
                                total,
                                fmt_bytes(pr.bytes_written),
                                if pr.estimated_total_bytes > 0 { fmt_bytes(pr.estimated_total_bytes) } else { "?".into() },
                                job.started.elapsed().as_secs().to_string(),
                            ],
                        ));
                    }
                    None => {
                        ui.add(egui::ProgressBar::new(0.0).text(tr("Đang mở video…")).desired_height(20.0));
                    }
                }
                if ui.button(tr("Hủy")).clicked() {
                    cancel_clicked = true;
                }
            });
            ui.add_space(8.0);
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if cancel_clicked {
            if let Some(job) = &self.job {
                job.cancel.store(true, Ordering::SeqCst);
            }
        }

        self.ui_notice(ui);

        let live_key = self
            .status
            .as_ref()
            .and_then(|s| s.as_ref().ok())
            .and_then(|s| s.wallpaper.as_deref())
            .filter(|s| !s.is_empty())
            .map(|s| worker::normalize_path_key(Path::new(s)));
        let saved_key = self
            .settings
            .current_wallpaper
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| worker::normalize_path_key(Path::new(s)));
        let player_state = self.status.as_ref().and_then(|s| s.as_ref().ok()).map(|s| s.state);
        let mut to_apply: Option<PathBuf> = None;
        let mut to_delete: Option<PathBuf> = None;
        let mut to_unapply = false;
        let mut visible_thumbs: Vec<String> = Vec::new();
        let mut missing_thumbs: Vec<(String, PathBuf)> = Vec::new();
        let mut want_add = false;
        let mut want_settings = false;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let sel_key = self
                .selected_path(ui.ctx())
                .map(|p| worker::normalize_path_key(&p));
            if let Some(e) = self.lib.iter().find(|e| sel_key.as_deref() == Some(e.norm_key.as_str())) {
                let is_live = live_key.as_deref() == Some(e.norm_key.as_str());
                let is_saved = saved_key.as_deref() == Some(e.norm_key.as_str());
                let is_loaded = is_live || is_saved;
                let is_current = is_live && player_state != Some(PlayerState::Idle);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if is_current {
                        egui::Frame::new()
                            .fill(p.success_bg)
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(RichText::new(tr("Đang dùng")).color(p.success_fg).small().strong());
                            });
                    }
                    ui.label(RichText::new(&e.name).size(28.0).strong().color(p.text_on_hero));
                });
                let meta_color = if e.header.is_ok() { p.text_on_hero_muted } else { p.danger };
                ui.label(RichText::new(&e.info).color(meta_color));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if is_current {
                        egui::Frame::new()
                            .fill(p.success_bg)
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(tr("Đang dùng")).color(p.success_fg).strong());
                            });
                    } else {
                        let label = if is_loaded { tr("Áp dụng lại") } else { tr("Áp dụng") };
                        if ui.add_enabled(e.header.is_ok() && !self.busy && !converting, theme::apply_button(&p, &label, false)).clicked() {
                            to_apply = Some(e.path.clone());
                        }
                    }
                    if is_loaded && ui.add_enabled(!self.busy, egui::Button::new(tr("Bỏ áp dụng"))).clicked() {
                        to_unapply = true;
                    }
                    if ui.add_enabled(!converting && !self.busy, theme::soft_danger_button(&p, &tr("Xóa"))).clicked() {
                        to_delete = Some(e.path.clone());
                    }
                });
                ui.add_space(8.0);
                if ui.clip_rect().height() >= 480.0 {
                    egui::ScrollArea::horizontal().id_salt("strip").show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for x in &self.lib {
                                let (r, resp) = ui.allocate_exact_size(egui::vec2(104.0, 58.0), egui::Sense::click());
                                if ui.is_rect_visible(r) {
                                    visible_thumbs.push(x.key.clone());
                                    if !self.thumbs.contains_key(&x.key)
                                        && !self.lib_thumb_pending.contains(&x.key)
                                        && !self.lib_thumb_failed.contains(&x.key)
                                        && !missing_thumbs.iter().any(|(k, _)| k == &x.key)
                                    {
                                        missing_thumbs.push((x.key.clone(), x.path.clone()));
                                    }
                                    ui.painter().rect_filled(r, 9.0, p.card_thumb_bg);
                                    if let Some(t) = self.thumbs.get(&x.key) {
                                        let uv = cover_uv(t.resolution_vec2(), r.size());
                                        egui::Image::new(t).uv(uv).corner_radius(9.0).paint_at(ui, r);
                                    }
                                    if x.norm_key == e.norm_key {
                                        ui.painter().rect_stroke(r, 9.0, Stroke::new(2.0, p.accent), egui::StrokeKind::Outside);
                                    }
                                    if resp.on_hover_text(&x.name).clicked() {
                                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("sel"), x.path.clone()));
                                    }
                                }
                            }
                        });
                    });
                }
                ui.add_space(10.0);
            } else {
                ui.add_space(18.0);
                show_start_title(ui, &p);
                ui.add_space(4.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("Thư viện trống. Bấm “+ Thêm video…” để thêm hình nền đầu tiên.")).color(p.text_on_hero_muted));
                });
                ui.add_space(14.0);
            }

            show_hero_label(ui, &tr("Thư viện"), 17.5, &p);
            ui.add_space(4.0);

            let gap = 12.0;
            let avail = ui.available_width();
            let cols = ((avail + gap) / (292.0 + gap)).floor().max(1.0) as usize;
            let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(240.0);
            let inner_w = card_w - 2.0; // viền 1px mỗi bên
            let thumb_h = (inner_w * 9.0 / 16.0).floor();
            let thumb_size = egui::vec2(inner_w, thumb_h);
            let add_card_h = if self.lib.is_empty() { thumb_h + 62.0 } else { thumb_h + 91.0 };

            let mut items: Vec<Option<&LibEntry>> = self.lib.iter().map(Some).collect();
            items.push(None); // Ô "+ Thêm video..." luôn nằm cuối lưới

            for row in items.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for slot in row {
                        match slot {
                            Some(e) => {
                                let is_live = live_key.as_deref() == Some(e.norm_key.as_str());
                                let is_saved = saved_key.as_deref() == Some(e.norm_key.as_str());
                                let is_loaded = is_live || is_saved;
                                let is_current = is_live && player_state != Some(PlayerState::Idle);
                                let can_apply = e.header.is_ok() && !is_current && !self.busy && !converting;
                                let border = if is_loaded {
                                    Stroke::new(2.0, p.accent)
                                } else {
                                    Stroke::new(1.0, p.border)
                                };

                                egui::Frame::new()
                                    .fill(p.surface)
                                    .stroke(border)
                                    .corner_radius(14.0)
                                    .inner_margin(0.0)
                                    .show(ui, |ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(inner_w);
                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);

                                            // Vùng ảnh thumbnail riêng biệt — không bị chồng lấn bởi nút Remove/Delete.
                                            let (thumb_rect, thumb_resp) = ui.allocate_exact_size(thumb_size, egui::Sense::click());
                                            let visible = ui.is_rect_visible(thumb_rect);
                                            if visible {
                                                visible_thumbs.push(e.key.clone());
                                                if !self.thumbs.contains_key(&e.key)
                                                    && !self.lib_thumb_pending.contains(&e.key)
                                                    && !self.lib_thumb_failed.contains(&e.key)
                                                    && !missing_thumbs.iter().any(|(k, _)| k == &e.key)
                                                {
                                                    missing_thumbs.push((e.key.clone(), e.path.clone()));
                                                }
                                                let top_corners = egui::CornerRadius { nw: 13, ne: 13, sw: 0, se: 0 };
                                                ui.painter().rect_filled(thumb_rect, top_corners, p.card_thumb_bg);
                                                if let Some(t) = self.thumbs.get(&e.key) {
                                                    let uv = cover_uv(t.resolution_vec2(), thumb_size);
                                                    egui::Image::new(t).uv(uv).corner_radius(top_corners).paint_at(ui, thumb_rect);
                                                }
                                                if thumb_resp.hovered() {
                                                    ui.painter().rect_filled(thumb_rect, top_corners, Color32::from_white_alpha(14));
                                                }
                                                if is_loaded {
                                                    let badge_text = if is_current { tr("Đang dùng") } else { tr("Áp dụng") };
                                                    let badge_col = if is_current { p.success } else { p.accent };
                                                    let badge_rect = egui::Rect::from_min_size(thumb_rect.min + egui::vec2(8.0, 8.0), egui::vec2(0.0, 22.0));
                                                    let galley = ui.painter().layout_no_wrap(badge_text, egui::FontId::proportional(11.5), p.text_on_hero);
                                                    let pill = egui::Rect::from_min_size(badge_rect.min, egui::vec2(galley.size().x + 22.0, 22.0));
                                                    ui.painter().rect_filled(pill, 11.0, p.badge_bg);
                                                    ui.painter().circle_filled(pill.left_center() + egui::vec2(10.0, 0.0), 3.5, badge_col);
                                                    ui.painter().galley(pill.left_center() + egui::vec2(17.0, -galley.size().y / 2.0), galley, p.text_on_hero);
                                                }
                                            }
                                            let thumb_resp = if visible {
                                                thumb_resp
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(format!("{}\n{}", e.info, tr("Nhấn đúp để áp dụng")))
                                            } else {
                                                thumb_resp
                                            };
                                            if thumb_resp.double_clicked() && can_apply {
                                                to_apply = Some(e.path.clone());
                                            } else if thumb_resp.clicked() {
                                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("sel"), e.path.clone()));
                                            }

                                            // Chân thẻ cố định: tên, thông số ngắn và hàng nút không bao giờ chồng lấn.
                                            egui::Frame::new()
                                                .inner_margin(egui::Margin::symmetric(10, 8))
                                                .show(ui, |ui| {
                                                    ui.vertical(|ui| {
                                                        ui.set_width((inner_w - 20.0).max(160.0));
                                                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                                        ui.add(egui::Label::new(RichText::new(&e.name).strong().color(p.text)).truncate());
                                                        let info_col = if e.header.is_ok() { p.text_muted } else { p.danger };
                                                        ui.add(egui::Label::new(RichText::new(&e.short_info).small().color(info_col)).truncate());
                                                        ui.add_space(2.0);
                                                        ui.horizontal_wrapped(|ui| {
                                                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                                            ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
                                                            if is_current {
                                                                egui::Frame::new()
                                                                    .fill(p.success_bg)
                                                                    .corner_radius(10.0)
                                                                    .inner_margin(egui::Margin::symmetric(10, 5))
                                                                    .show(ui, |ui| {
                                                                        ui.label(RichText::new(tr("Đang dùng")).color(p.success_fg).strong());
                                                                    });
                                                            } else {
                                                                let label = if is_loaded { tr("Áp dụng lại") } else { tr("Áp dụng") };
                                                                if ui.add_enabled(can_apply, theme::apply_button(&p, &label, false)).clicked() {
                                                                    to_apply = Some(e.path.clone());
                                                                }
                                                            }
                                                            if is_loaded
                                                                && ui.add_enabled(!self.busy, egui::Button::new(tr("Bỏ áp dụng")).corner_radius(10.0).min_size(egui::vec2(0.0, 28.0))).clicked()
                                                            {
                                                                to_unapply = true;
                                                            }
                                                            if ui
                                                                .add_enabled(!converting && !self.busy, theme::soft_danger_button(&p, &tr("Xóa")))
                                                                .on_hover_text(tr("Xóa"))
                                                                .clicked()
                                                            {
                                                                to_delete = Some(e.path.clone());
                                                            }
                                                        });
                                                    });
                                                });
                                        });
                                    });
                            }
                            None => {
                                let (rect, resp) = ui.allocate_exact_size(egui::vec2(inner_w, add_card_h), egui::Sense::click());
                                let can_add = self.job.is_none() && !self.picking && !self.busy;
                                let hot = can_add && resp.hovered();
                                ui.painter().rect_filled(rect, 14.0, if hot { p.surface_hover } else { p.surface });
                                ui.painter().rect_stroke(
                                    rect,
                                    14.0,
                                    Stroke::new(if hot { 1.8 } else { 1.2 }, if hot { p.accent } else { p.accent.gamma_multiply(0.45) }),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    tr("＋ Thêm video…").replace('＋', "+"),
                                    egui::FontId::proportional(16.0),
                                    if !can_add { p.text_muted } else if hot { p.accent } else { p.text },
                                );
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && can_add {
                                    want_add = true;
                                }
                            }
                        }
                    }
                });
                ui.add_space(gap);
            }

            ui.add_space(6.0);
            theme::card_frame(&p, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(worker::target_text(&self.settings, self.convert_mode))
                        .on_hover_text(tr("Đổi độ phân giải…"))
                        .clicked()
                    {
                        want_settings = true;
                    }
                    ui.separator();
                    ui.label(RichText::new(tr("FPS tối đa khi chuyển đổi")).small().color(p.text_muted));
                    for fps in [15u32, 30, 60, 120, 240] {
                        let on = self.convert_fps == fps;
                        let btn = egui::Button::new(RichText::new(format!("{fps}")).color(if on { p.accent_fg } else { p.text }).strong())
                            .fill(if on { p.accent } else { p.widget_bg })
                            .stroke(Stroke::new(1.0, if on { p.accent } else { p.border }))
                            .corner_radius(8.0)
                            .min_size(egui::vec2(38.0, 26.0));
                        if ui.add(btn).clicked() {
                            self.convert_fps = fps;
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new(fmt_bytes(self.cache_bytes)).small().color(p.text_muted));
                    let can_delete_all = !self.lib.is_empty() && !converting && !self.busy;
                    if ui
                        .add_enabled(can_delete_all, theme::soft_danger_button(&p, &tr("Xóa hết dữ liệu")))
                        .on_hover_text(fmt_bytes(self.cache_bytes))
                        .clicked()
                    {
                        self.confirm_delete_all = true;
                    }
                });
            });
            ui.add_space(8.0);
        });

        for key in &visible_thumbs {
            if self.thumbs.contains_key(key) {
                self.touch_lib_thumb(key);
            }
        }
        self.evict_lib_thumbs(&visible_thumbs);

        if !missing_thumbs.is_empty() {
            for (k, _) in &missing_thumbs {
                self.lib_thumb_pending.insert(k.clone());
            }
            self.spawn(&ctx, move |tx, ctx| {
                for (key, path) in missing_thumbs {
                    let decoded = decode_image_path(&path.with_extension("jpg"), THUMB_MAX_W, THUMB_MAX_H);
                    if tx.send(UiMsg::LibThumb(key, decoded)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }

        if want_add {
            self.pick_file(&ctx);
        }
        if want_settings {
            self.switch_tab(Tab::Settings, &ctx);
        }
        if let Some(path) = to_apply {
            self.apply(path, &ctx);
        }
        if let Some(path) = to_delete {
            self.delete_one(path, &ctx);
        }
        if to_unapply {
            self.unapply(&ctx);
        }
    }

    fn ui_resolution(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.label(RichText::new(tr("Độ phân giải chuyển đổi")).strong().size(15.0));
        let idle = self.job.is_none();
        ui.add_enabled_ui(idle, |ui| {
            for preset in [ResolutionPreset::P720, ResolutionPreset::P1080, ResolutionPreset::P1440, ResolutionPreset::P2160] {
                let (w, h) = preset.dimensions().unwrap_or((1920, 1080));
                let codec = match preset {
                    ResolutionPreset::P720 | ResolutionPreset::P1080 => "H.264",
                    _ => optimal_codec_for_size(w, h).label(),
                };
                ui.radio_value(&mut self.settings.convert_preset, preset, format!("{} ({w}×{h} – {codec})", preset.label()));
            }
            ui.radio_value(&mut self.settings.convert_preset, ResolutionPreset::Custom, tr("Tùy chọn"));

            if self.settings.convert_preset == ResolutionPreset::Custom {
                ui.indent("custom_resolution", |ui| {
                    ui.checkbox(&mut self.settings.custom_native, tr("Giữ kích thước gốc của video nguồn"));
                    if !self.settings.custom_native {
                        ui.horizontal(|ui| {
                            size_input(ui, &p, &tr("Rộng"), &mut self.settings.custom_width);
                            ui.label(RichText::new("×").size(18.0).color(p.text_muted));
                            size_input(ui, &p, &tr("Cao"), &mut self.settings.custom_height);
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Codec:");
                        ui.radio_value(&mut self.settings.custom_codec, CustomCodec::Auto, tr("Tự động (tối ưu)"));
                        ui.radio_value(&mut self.settings.custom_codec, CustomCodec::H264, "H.264");
                        ui.radio_value(&mut self.settings.custom_codec, CustomCodec::Hevc, "H.265");
                    });
                });
            }
        });
        if !idle {
            ui.label(RichText::new(tr("Đang chuyển đổi, chưa đổi được độ phân giải.")).small().color(p.text_muted));
        }
    }

    fn set_hotkey(&mut self, which: u8, combo: String) {
        if which == 0 {
            self.settings.hotkey_next = combo;
        } else {
            self.settings.hotkey_prev = combo;
        }
    }

    fn ui_hotkey_row(&mut self, ui: &mut egui::Ui, label: String, which: u8) {
        let current = if which == 0 { self.settings.hotkey_next.clone() } else { self.settings.hotkey_prev.clone() };
        let recording = self.recording_hotkey == Some(which);
        let mut clear = false;
        let mut toggle = false;
        ui.horizontal(|ui| {
            ui.label(label);
            let text = if recording {
                tr("Nhấn tổ hợp phím…")
            } else if current.is_empty() {
                tr("Chưa đặt")
            } else {
                current.clone()
            };
            if ui.button(RichText::new(text).monospace()).clicked() {
                toggle = true;
            }
            if !current.is_empty() && ui.small_button(tr("Xóa")).clicked() {
                clear = true;
            }
        });
        if toggle {
            self.recording_hotkey = if recording { None } else { Some(which) };
        }
        if clear {
            self.set_hotkey(which, String::new());
            if recording {
                self.recording_hotkey = None;
            }
        }
        if self.recording_hotkey == Some(which) {
            let captured = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
            });
            if let Some((key, m)) = captured {
                if key == egui::Key::Escape {
                    self.recording_hotkey = None;
                } else if let Some(name) = hotkey_key_name(key) {
                    let is_fn = name.len() > 1 && name.starts_with('F') && name[1..].chars().all(|c| c.is_ascii_digit());
                    if m.ctrl || m.alt || m.shift || is_fn {
                        let mut parts: Vec<&str> = Vec::new();
                        if m.ctrl {
                            parts.push("Ctrl");
                        }
                        if m.alt {
                            parts.push("Alt");
                        }
                        if m.shift {
                            parts.push("Shift");
                        }
                        parts.push(name);
                        self.set_hotkey(which, parts.join("+"));
                        self.recording_hotkey = None;
                    }
                }
            }
        }
    }

    fn ui_settings(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let before = self.settings.clone();
        self.ui_notice(ui);
        let p = self.palette;

        let mut pick_lang: Option<Lang> = None;
        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Ngôn ngữ")).strong().size(15.0));
            let cur = i18n::get();
            egui::ComboBox::from_id_salt("language").selected_text(cur.native_name()).show_ui(ui, |ui| {
                for l in i18n::ALL {
                    if ui.selectable_label(l == cur, l.native_name()).clicked() {
                        pick_lang = Some(l);
                    }
                }
            });
        });
        if let Some(l) = pick_lang {
            self.change_language(l, &ctx);
        }

        let mut pick_theme: Option<ThemeMode> = None;
        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Giao diện")).strong().size(15.0));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Chủ đề")).color(p.text_muted));
                for (mode, label) in [
                    (ThemeMode::Dark, tr("Tối")),
                    (ThemeMode::Light, tr("Sáng")),
                    (ThemeMode::System, tr("Theo hệ thống")),
                ] {
                    let on = self.settings.theme_mode == mode;
                    let btn = egui::Button::new(RichText::new(label).color(if on { p.accent_fg } else { p.text }).strong())
                        .fill(if on { p.accent } else { p.widget_bg })
                        .stroke(Stroke::new(1.0, if on { p.accent } else { p.border }))
                        .corner_radius(10.0);
                    if ui.add(btn).clicked() {
                        pick_theme = Some(mode);
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.color_edit_button_srgb(&mut self.settings.bg_color);
                ui.label(tr("Màu nền"));
                ui.add_space(10.0);
                ui.color_edit_button_srgb(&mut self.settings.text_color);
                ui.label(tr("Màu chữ"));
                ui.add_space(10.0);
                if ui.button(tr("Màu mặc định")).clicked() {
                    let is_dark = theme::resolve_is_dark(self.settings.theme_mode, ctx.system_theme());
                    let (bg, fg) = default_colors_for(is_dark);
                    self.settings.bg_color = bg;
                    self.settings.text_color = fg;
                }
            });
        });
        if let Some(m) = pick_theme {
            self.set_theme_mode(m, &ctx);
        }

        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Tốc độ khung hình phát")).strong().size(15.0));
            ui.horizontal_wrapped(|ui| {
                for fps in [15u32, 30, 60, 120, 240] {
                    ui.radio_value(&mut self.settings.fps, fps, format!("{fps} FPS"));
                }
            });
        });
        section(ui, &p, |ui| self.ui_resolution(ui));
        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Tự dừng cứng (Hard Pause) – nhả GPU và tệp")).strong().size(15.0));
            ui.checkbox(&mut self.settings.pause_on_fullscreen, tr("Khi có ứng dụng toàn màn hình (game, video)"));
            ui.checkbox(&mut self.settings.pause_on_maximized, tr("Khi có cửa sổ đang phóng to (maximized)"));
            ui.checkbox(&mut self.settings.pause_on_battery, tr("Khi laptop dùng pin (rút sạc)"));
        });
        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Hệ thống")).strong().size(15.0));
            ui.checkbox(&mut self.settings.sync_all_monitors, tr("Đồng bộ hình nền trên tất cả màn hình"));
            ui.checkbox(&mut self.settings.autostart, tr("Khởi động nền động cùng Windows"));
            ui.checkbox(&mut self.settings.check_updates, tr("Tự kiểm tra bản cập nhật (mỗi ngày một lần)"));
        });
        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Màn hình khóa")).strong().size(15.0));
            if ui.add_enabled(!self.picking_lock, egui::Button::new(tr("Chọn ảnh làm màn hình khóa…"))).clicked() {
                self.pick_lock_image(&ctx);
            }
            if self.picking_lock {
                ui.label(RichText::new(tr("Đang mở hộp chọn ảnh…")).small().color(p.text_muted));
            }
        });
        section(ui, &p, |ui| {
            ui.label(RichText::new(tr("Phím tắt đổi hình nền")).strong().size(15.0));
            ui.label(
                RichText::new(tr("Đổi hình nền ngay cả khi không mở Studio. Bấm nút rồi nhấn tổ hợp phím mới; Esc để hủy."))
                    .small()
                    .color(p.text_muted),
            );
            self.ui_hotkey_row(ui, tr("Hình nền kế tiếp"), 0);
            self.ui_hotkey_row(ui, tr("Hình nền trước đó"), 1);
        });

        if self.settings.autostart != before.autostart {
            self.autostart_dirty = true;
        }
        if self.settings != before {
            self.settings_dirty = true;
            self.sync_theme(&ctx);
        }
        if self.settings_dirty && !ui.input(|i| i.pointer.any_down()) {
            self.flush_dirty_settings(&ctx);
        }

        ui.add_space(12.0);
    }

    fn ui_confirm_delete_all(&mut self, ctx: &egui::Context) {
        if !self.confirm_delete_all {
            return;
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut confirm = false;
        let p = self.palette;
        egui::Window::new(tr("Xóa hết dữ liệu?"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(trf(
                    "Sẽ dừng hình nền hiện tại và xóa toàn bộ {0} tệp .rwp ({1}).",
                    &[self.lib.len().to_string(), fmt_bytes(self.cache_bytes)],
                ));
                ui.label(RichText::new(tr("Hành động này không thể hoàn tác.")).color(p.text_muted));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(theme::danger_button(&p, &tr("Xóa hết"))).clicked() {
                        confirm = true;
                    }
                    if ui.button(tr("Hủy")).clicked() {
                        close = true;
                    }
                });
            });
        if confirm {
            self.confirm_delete_all = false;
            self.delete_all(ctx);
        } else if close {
            self.confirm_delete_all = false;
        }
    }

    fn ui_title_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette;
        let total = ui.max_rect().width();
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));

        // Bắt kéo/nhấn đúp trên vùng trống phía sau nút bấm (cửa sổ không viền trên Windows & Linux).
        let over_controls = ui
            .input(|i| i.pointer.hover_pos())
            .is_some_and(|pos| self.title_controls_rect.expand(2.0).contains(pos));
        if !over_controls {
            let drag_area = egui::Rect::from_min_max(
                ui.max_rect().min,
                egui::pos2((ui.max_rect().right() - 156.0).max(ui.max_rect().left()), ui.max_rect().bottom()),
            );
            let drag = ui.interact(drag_area, egui::Id::unique("title_drag"), egui::Sense::click_and_drag());
            if drag.double_clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            } else if drag.drag_started() {
                if maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
            }
        }

        let widths_id = egui::Id::unique("bar_widths");
        let (tabs_w, right_w): (f32, f32) = ui.data(|d| d.get_temp(widths_id)).unwrap_or((360.0, 290.0));
        let mut new_tabs_w = tabs_w;
        let mut new_right_w = right_w;
        let mut left_w = 190.0;

        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            let row_start = ui.cursor().left();
            let tex = self.logo.get_or_insert_with(|| {
                ctx.load_texture(
                    "logo",
                    egui::ColorImage::from_rgba_unmultiplied([ICON_UI_W as usize, ICON_UI_H as usize], include_bytes!("../icon_ui.rgba")),
                    egui::TextureOptions::LINEAR,
                )
            });
            ui.image((tex.id(), egui::vec2(26.0, 26.0)));
            ui.label(RichText::new("Sky Wallpaper").size(18.0).strong().color(p.text));
            left_w = (ui.cursor().left() - row_start).max(150.0);

            // Hysteresis để không bị nhấp nháy 1 hàng <-> 2 hàng quanh ngưỡng bề rộng.
            let needed = left_w + tabs_w + right_w + 48.0;
            let one_row = if self.header_one_row {
                needed <= total + 12.0
            } else {
                needed + 24.0 <= total
            };
            self.header_one_row = one_row;

            if one_row {
                let room = (total - left_w - tabs_w - right_w - 24.0).max(12.0);
                let ideal = ((total - tabs_w) * 0.5 - left_w).clamp(12.0, room);
                ui.add_space(ideal);
                new_tabs_w = self.ui_tabs(ui);
            }

            // Góc phải: cụm nút điều khiển cửa sổ (— □ ×) | nút Sáng/Tối, +, tài khoản.
            let mut right_min_x = ui.max_rect().right();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let r_close = title_icon_button(ui, &p, WindowIcon::Close, &tr("Đóng"), true);
                if r_close.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                let max_icon = if maximized { WindowIcon::Restore } else { WindowIcon::Maximize };
                let max_tip = if maximized { tr("Khôi phục") } else { tr("Phóng to") };
                let r_max = title_icon_button(ui, &p, max_icon, &max_tip, false);
                if r_max.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                let r_min = title_icon_button(ui, &p, WindowIcon::Minimize, &tr("Thu nhỏ"), false);
                if r_min.clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                let (div_r, _) = ui.allocate_exact_size(egui::vec2(9.0, 20.0), egui::Sense::hover());
                ui.painter().vline(div_r.center().x, div_r.y_range().shrink(2.0), Stroke::new(1.0, p.border));
                let theme_icon = if p.is_dark { WindowIcon::Sun } else { WindowIcon::Moon };
                let r_theme = title_icon_button(ui, &p, theme_icon, &tr("Chuyển nhanh chế độ Sáng / Tối"), false);
                if r_theme.clicked() {
                    self.toggle_dark_light(&ctx);
                }
                self.title_controls_rect = r_close.rect.union(r_max.rect).union(r_min.rect).union(r_theme.rect);
                right_min_x = self.title_controls_rect.left();

                ui.add_space(4.0);
                let can_add = self.job.is_none() && !self.picking && !self.busy;
                let plus = egui::Button::new(RichText::new("+").size(17.0).strong().color(p.text))
                    .min_size(egui::vec2(30.0, 28.0))
                    .corner_radius(9.0);
                let r_plus = ui.add_enabled(can_add, plus).on_hover_text(tr("＋ Thêm video…").replace('＋', "+"));
                right_min_x = right_min_x.min(r_plus.rect.left());
                if r_plus.clicked() {
                    self.switch_tab(Tab::Library, &ctx);
                    self.pick_file(&ctx);
                }

                // Đo đúng phần tử tài khoản bằng min_rect cục bộ (không lấy toàn bộ khoảng trống còn lại!).
                let acct_resp = ui.scope(|ui| {
                    self.ui_account(ui);
                });
                right_min_x = right_min_x.min(acct_resp.response.rect.left());
            });
            new_right_w = (ui.max_rect().right() - right_min_x).max(160.0);
        });

        if !self.header_one_row {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let pad = ((total - tabs_w) * 0.5).max(0.0);
                ui.add_space(pad);
                new_tabs_w = self.ui_tabs(ui);
            });
        }

        if (new_tabs_w - tabs_w).abs() > 2.0 || (new_right_w - right_w).abs() > 2.0 {
            ui.data_mut(|d| d.insert_temp(widths_id, (new_tabs_w, new_right_w)));
            ctx.request_repaint();
        }
    }
}

impl eframe::App for StudioApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.palette.bg_opaque;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.win_frame_installed {
            self.win_frame_installed = crate::sys::install_borderless_frame();
        }
        self.drain_messages(&ctx);
        self.sync_theme(&ctx);
        self.paint_backdrop(ui);
        resize_edges(ui, self.title_controls_rect);

        let p = self.palette;
        let header_frame = egui::Frame::new()
            .fill(p.header_bg)
            .inner_margin(egui::Margin::symmetric(14, 8));
        let header_resp = egui::Panel::top("tabs").frame(header_frame).show_separator_line(false).show(ui, |ui| {
            self.ui_title_bar(ui);
        });
        ui.painter().hline(
            header_resp.response.rect.x_range(),
            header_resp.response.rect.bottom() - 0.5,
            Stroke::new(1.0, p.border),
        );

        let player_note: Option<String> = match &self.status {
            Some(Ok(s)) if !crate::sys::is_own_player(&s.exe) => Some(if s.exe.is_empty() {
                tr("rwp-player đang chạy là bản cũ (không báo đường dẫn), có thể không phát được H.265.")
            } else {
                trf("rwp-player đang chạy từ {0}, khác bản nằm cạnh Studio này, có thể không phát được H.265.", &[s.exe.clone()])
            }),
            _ => None,
        };
        let mut do_restart_player = false;

        let footer_frame = egui::Frame::new()
            .fill(p.footer_bg)
            .inner_margin(egui::Margin::symmetric(14, 8));
        let footer_resp = egui::Panel::bottom("status").frame(footer_frame).show_separator_line(false).show(ui, |ui| {
            let (text, color) = self.status_text();
            if let Some(note) = &player_note {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(p.warning, note);
                    if ui.add_enabled(!self.busy, egui::Button::new(tr("Chạy lại bằng bản này"))).clicked() {
                        do_restart_player = true;
                    }
                });
            }
            ui.horizontal(|ui| {
                let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 4.0, color);
                ui.label(RichText::new(text).color(p.text));
                let not_running = matches!(&self.status, Some(Err(_)));
                if not_running && ui.small_button(tr("Khởi động rwp-player")).clicked() {
                    let tx = self.tx.clone();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = worker::ensure_player() {
                            let _ = tx.send(UiMsg::BgError(e));
                        } else {
                            let st = worker::get_status().map_err(|e| e.to_string());
                            let _ = tx.send(UiMsg::Status(st));
                        }
                        ctx2.request_repaint();
                    });
                }
            });
        });
        ui.painter().hline(
            footer_resp.response.rect.x_range(),
            footer_resp.response.rect.top() + 0.5,
            Stroke::new(1.0, p.border),
        );

        if let Some(code) = self.login_code.clone() {
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            egui::Window::new(tr("Đăng nhập GitHub"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(&ctx, |ui| {
                    ui.label(tr("Nhập mã này trên trang GitHub vừa mở (đã chép sẵn):"));
                    ui.label(RichText::new(&code).size(30.0).strong().monospace());
                    ui.horizontal(|ui| {
                        if ui.button(tr("Mở trang GitHub")).clicked() {
                            crate::sys::open_url("https://github.com/login/device");
                        }
                        if ui.button(tr("Ẩn")).clicked() || esc {
                            self.login_code = None;
                        }
                    });
                });
        }

        self.ui_terms(&ctx);
        self.ui_submit_name(&ctx);

        let middle = egui::Frame::new().fill(Color32::TRANSPARENT).inner_margin(egui::Margin::symmetric(16, 10));
        egui::CentralPanel::default().frame(middle).show(ui, |ui| match self.tab {
            Tab::Library => self.ui_library(ui),
            Tab::Samples => self.ui_samples(ui),
            Tab::Profile => self.ui_profile(ui),
            Tab::Settings => {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.ui_settings(ui));
            }
        });

        self.ui_confirm_delete_all(&ctx);

        if !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            let fg = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("window_border"),
            ));
            fg.rect_stroke(
                ctx.content_rect(),
                0.0,
                Stroke::new(1.0, p.border),
                egui::StrokeKind::Inside,
            );
        }

        if do_restart_player {
            self.restart_player(&ctx);
        }

        if !self.settled {
            let now = Instant::now();
            let until = *self.settle_until.get_or_insert(now + Duration::from_millis(1500));
            if now >= until {
                self.settled = true;
                self.settle_until = None;
            } else {
                ctx.request_repaint_after(until - now);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings_dirty {
            self.settings = self.settings.clone().normalized();
            self.settings.current_wallpaper = AppSettings::load().current_wallpaper;
            let _ = self.settings.save();
            if self.autostart_dirty {
                let _ = crate::sys::set_autostart(self.settings.autostart);
            }
        }
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::SeqCst);
            let t0 = Instant::now();
            while !job.done.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_sample(name: &str, id: &str, author: &str) -> Sample {
        Sample {
            name: name.into(),
            url: format!("https://github.com/HordSky/sky-wallpaper/releases/download/samples/{id}.mp4"),
            sha256: "0".repeat(64),
            license: "CC0".into(),
            author: author.into(),
            thumb: String::new(),
        }
    }

    #[test]
    fn cover_uv_handles_invalid_dimensions() {
        let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        assert_eq!(cover_uv(egui::vec2(0.0, 1080.0), egui::vec2(300.0, 200.0)), full);
        assert_eq!(cover_uv(egui::vec2(1920.0, 0.0), egui::vec2(300.0, 200.0)), full);
        assert_eq!(cover_uv(egui::vec2(1920.0, 1080.0), egui::vec2(0.0, 0.0)), full);
    }

    #[test]
    fn cover_uv_keeps_aspect_bounds_within_unit_square() {
        let uv = cover_uv(egui::vec2(3840.0, 1080.0), egui::vec2(160.0, 90.0));
        assert!(uv.left() >= 0.0 && uv.right() <= 1.0);
        assert!(uv.top() >= 0.0 && uv.bottom() <= 1.0);
        assert!((uv.width() - 0.5).abs() < 0.01);
        assert!((uv.height() - 1.0).abs() < 0.01);
    }

    #[test]
    fn tokenize_query_splits_and_lowercases() {
        assert!(tokenize_query("").is_empty());
        assert!(tokenize_query("   \t\n ").is_empty());
        assert_eq!(tokenize_query("  Mây   Trời  @Elaina  "), vec!["mây", "trời", "@elaina"]);
    }

    #[test]
    fn sample_matches_name_author_and_display_name() {
        let s = mk_sample("Starry Night Sky", "starry-1", "Elaina2026");
        assert!(sample_matches(&s, "Hoàng Anh", &[]));
        assert!(sample_matches(&s, "Hoàng Anh", &tokenize_query("starry sky")));
        assert!(sample_matches(&s, "Hoàng Anh", &tokenize_query("@elaina2026")));
        assert!(sample_matches(&s, "Hoàng Anh", &tokenize_query("hoàng night")));
        assert!(!sample_matches(&s, "Hoàng Anh", &tokenize_query("starry ocean")));
        assert!(!sample_matches(&s, "Hoàng Anh", &tokenize_query("@someoneelse")));
    }

    #[test]
    fn sort_sample_refs_orders_all_modes() {
        let a = mk_sample("Zeta", "a", "u1");
        let b = mk_sample("Alpha", "b", "u2");
        let c = mk_sample("Middle", "c", "u3");
        let mut stats = online::Stats::default();
        stats.likes.insert("a".into(), 50);
        stats.downloads.insert("a".into(), 10); // total 60
        stats.likes.insert("b".into(), 5);
        stats.downloads.insert("b".into(), 100); // total 105
        stats.likes.insert("c".into(), 20);
        stats.downloads.insert("c".into(), 60); // total 80

        let mut v = vec![&a, &b, &c];
        sort_sample_refs(&mut v, &stats, SampleSort::Popular);
        assert_eq!(v.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Alpha", "Middle", "Zeta"]);

        sort_sample_refs(&mut v, &stats, SampleSort::Downloads);
        assert_eq!(v.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Alpha", "Middle", "Zeta"]);

        sort_sample_refs(&mut v, &stats, SampleSort::Likes);
        assert_eq!(v.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Zeta", "Middle", "Alpha"]);

        sort_sample_refs(&mut v, &stats, SampleSort::Name);
        assert_eq!(v.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["Alpha", "Middle", "Zeta"]);
    }
}
