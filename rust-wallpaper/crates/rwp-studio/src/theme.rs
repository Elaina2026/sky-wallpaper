//! Bảng màu Dark / Light / System cho Studio, hàm áp dụng vào egui và vẽ biểu tượng vector.

use eframe::egui::{self, Color32, RichText, Stroke};
use rwp_common::settings::{DEFAULT_BG_COLOR, DEFAULT_LIGHT_BG_COLOR, DEFAULT_LIGHT_TEXT_COLOR, DEFAULT_TEXT_COLOR, ThemeMode};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowIcon {
    Minimize,
    Maximize,
    Restore,
    Close,
    Sun,
    Moon,
    Dismiss,
    Search,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub custom_bg: bool,
    pub custom_text: bool,
    pub bg: Color32,
    pub bg_opaque: Color32,
    pub header_bg: Color32,
    pub footer_bg: Color32,
    pub window_fill: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub field: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_on_hero: Color32,
    pub text_on_hero_muted: Color32,
    pub hero_scrim: Color32,
    pub accent: Color32,
    pub accent_fg: Color32,
    pub tab_track: Color32,
    pub tab_inactive_fg: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub success_fg: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub danger_hover: Color32,
    pub danger_fg: Color32,
    pub window_btn_fg: Color32,
    pub window_btn_hover: Color32,
    pub close_btn_hover: Color32,
    pub badge_bg: Color32,
    pub card_thumb_bg: Color32,
    pub card_shade: Color32,
    pub like_active: Color32,
    pub widget_bg: Color32,
    pub widget_hover: Color32,
}

/// Độ sáng tương đối theo chuẩn sRGB / WCAG 2.1 (0.0 = đen, 1.0 = trắng).
pub fn luminance(c: Color32) -> f32 {
    fn lin(ch: u8) -> f32 {
        let s = ch as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    }
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

#[cfg(test)]
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let la = luminance(a);
    let lb = luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn shift(rgb: [u8; 3], delta: i16) -> Color32 {
    let clamp = |v: u8| (v as i16 + delta).clamp(0, 255) as u8;
    Color32::from_rgb(clamp(rgb[0]), clamp(rgb[1]), clamp(rgb[2]))
}

pub fn resolve_is_dark(mode: ThemeMode, system_theme: Option<egui::Theme>) -> bool {
    match mode {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => !matches!(system_theme, Some(egui::Theme::Light)),
    }
}

/// Dựng bảng màu hoàn chỉnh. Nếu người dùng chọn màu nền/chữ tùy chỉnh khác mặc định,
/// giữ màu đó nhưng tự cân chỉnh độ sáng mặt thẻ / ô nhập / viền để chữ luôn rõ.
pub fn build_palette(mode_is_dark: bool, bg_color: [u8; 3], text_color: [u8; 3], use_acrylic: bool) -> ThemePalette {
    let custom_bg = bg_color != DEFAULT_BG_COLOR && bg_color != DEFAULT_LIGHT_BG_COLOR;
    let custom_text = text_color != DEFAULT_TEXT_COLOR && text_color != DEFAULT_LIGHT_TEXT_COLOR;

    let eff_bg = if custom_bg {
        bg_color
    } else if mode_is_dark {
        DEFAULT_BG_COLOR
    } else {
        DEFAULT_LIGHT_BG_COLOR
    };

    // Nếu người dùng tự chọn nền sáng trong Dark mode (hoặc ngược lại), bám theo độ sáng nền thật.
    let is_dark = if custom_bg {
        luminance(Color32::from_rgb(eff_bg[0], eff_bg[1], eff_bg[2])) < 0.45
    } else {
        mode_is_dark
    };

    let bg_opaque = Color32::from_rgb(eff_bg[0], eff_bg[1], eff_bg[2]);
    let bg_alpha = if use_acrylic && !custom_bg {
        if is_dark { 196 } else { 220 }
    } else {
        255
    };
    let bg = Color32::from_rgba_unmultiplied(eff_bg[0], eff_bg[1], eff_bg[2], bg_alpha);

    let text = if custom_text {
        Color32::from_rgb(text_color[0], text_color[1], text_color[2])
    } else if is_dark {
        Color32::from_rgb(235, 238, 245)
    } else {
        Color32::from_rgb(20, 24, 34)
    };

    if is_dark {
        let surface = if custom_bg {
            shift(eff_bg, 14)
        } else {
            Color32::from_rgb(24, 28, 39)
        };
        let surface_hover = if custom_bg {
            shift(eff_bg, 24)
        } else {
            Color32::from_rgb(33, 39, 54)
        };
        let header_bg = if custom_bg {
            shift(eff_bg, 4)
        } else {
            Color32::from_rgb(13, 16, 24)
        };
        let footer_bg = if custom_bg {
            shift(eff_bg, -3)
        } else {
            Color32::from_rgb(11, 13, 20)
        };
        ThemePalette {
            is_dark: true,
            custom_bg,
            custom_text,
            bg,
            bg_opaque,
            header_bg,
            footer_bg,
            window_fill: Color32::from_rgb(22, 26, 36),
            surface,
            surface_hover,
            border: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            border_strong: Color32::from_rgb(125, 211, 252),
            field: if custom_bg { shift(eff_bg, -6) } else { Color32::from_rgb(14, 17, 25) },
            text,
            text_muted: Color32::from_rgb(164, 172, 190),
            text_on_hero: Color32::from_rgb(248, 250, 252),
            text_on_hero_muted: Color32::from_rgba_unmultiplied(226, 232, 240, 220),
            hero_scrim: Color32::from_rgba_unmultiplied(8, 10, 16, 185),
            accent: Color32::from_rgb(125, 211, 252),
            accent_fg: Color32::from_rgb(12, 18, 30),
            tab_track: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            tab_inactive_fg: Color32::from_rgb(198, 206, 222),
            success: Color32::from_rgb(74, 222, 128),
            success_bg: Color32::from_rgb(22, 74, 52),
            success_fg: Color32::from_rgb(196, 248, 214),
            warning: Color32::from_rgb(250, 204, 92),
            danger: Color32::from_rgb(248, 113, 113),
            danger_bg: Color32::from_rgb(185, 42, 42),
            danger_hover: Color32::from_rgb(220, 53, 53),
            danger_fg: Color32::WHITE,
            window_btn_fg: Color32::from_rgb(222, 228, 238),
            window_btn_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 28),
            close_btn_hover: Color32::from_rgb(225, 42, 56),
            badge_bg: Color32::from_rgba_unmultiplied(12, 16, 24, 215),
            card_thumb_bg: Color32::from_rgb(16, 20, 28),
            card_shade: Color32::from_rgba_unmultiplied(6, 8, 14, 175),
            like_active: Color32::from_rgb(251, 113, 133),
            widget_bg: Color32::from_rgb(38, 44, 60),
            widget_hover: Color32::from_rgb(54, 62, 82),
        }
    } else {
        let surface = if custom_bg { shift(eff_bg, 10) } else { Color32::from_rgb(255, 255, 255) };
        let surface_hover = if custom_bg { shift(eff_bg, -6) } else { Color32::from_rgb(245, 247, 251) };
        let header_bg = if custom_bg {
            Color32::from_rgb(eff_bg[0], eff_bg[1], eff_bg[2])
        } else {
            Color32::from_rgb(248, 250, 253)
        };
        let footer_bg = if custom_bg { shift(eff_bg, -8) } else { Color32::from_rgb(235, 239, 246) };
        ThemePalette {
            is_dark: false,
            custom_bg,
            custom_text,
            bg,
            bg_opaque,
            header_bg,
            footer_bg,
            window_fill: Color32::from_rgb(255, 255, 255),
            surface,
            surface_hover,
            border: Color32::from_rgba_unmultiplied(15, 23, 42, 28),
            border_strong: Color32::from_rgb(3, 105, 161),
            field: if custom_bg { shift(eff_bg, -10) } else { Color32::from_rgb(234, 238, 246) },
            text,
            text_muted: Color32::from_rgb(82, 92, 112),
            text_on_hero: Color32::from_rgb(248, 250, 252),
            text_on_hero_muted: Color32::from_rgba_unmultiplied(226, 232, 240, 230),
            hero_scrim: Color32::from_rgba_unmultiplied(12, 18, 28, 175),
            accent: Color32::from_rgb(3, 105, 161),
            accent_fg: Color32::WHITE,
            tab_track: Color32::from_rgba_unmultiplied(15, 23, 42, 16),
            tab_inactive_fg: Color32::from_rgb(51, 65, 85),
            success: Color32::from_rgb(21, 128, 61),
            success_bg: Color32::from_rgb(22, 101, 52),
            success_fg: Color32::from_rgb(236, 253, 245),
            warning: Color32::from_rgb(180, 83, 9),
            danger: Color32::from_rgb(185, 28, 28),
            danger_bg: Color32::from_rgb(220, 38, 38),
            danger_hover: Color32::from_rgb(185, 28, 28),
            danger_fg: Color32::WHITE,
            window_btn_fg: Color32::from_rgb(30, 41, 59),
            window_btn_hover: Color32::from_rgba_unmultiplied(15, 23, 42, 20),
            close_btn_hover: Color32::from_rgb(225, 42, 56),
            badge_bg: Color32::from_rgba_unmultiplied(15, 23, 42, 210),
            card_thumb_bg: Color32::from_rgb(226, 232, 240),
            card_shade: Color32::from_rgba_unmultiplied(15, 23, 42, 165),
            like_active: Color32::from_rgb(225, 29, 72),
            widget_bg: Color32::from_rgb(226, 232, 240),
            widget_hover: Color32::from_rgb(203, 213, 225),
        }
    }
}

pub fn apply_visuals(ctx: &egui::Context, p: &ThemePalette) {
    let mut v = if p.is_dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.window_fill;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.surface_hover;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = if p.is_dark {
        Color32::from_rgb(42, 74, 108)
    } else {
        Color32::from_rgb(186, 230, 253)
    };
    v.selection.stroke = Stroke::new(1.0, p.accent);
    // Luôn ghi rõ override_text_color (None khi dùng mặc định) để sửa lỗi kẹt màu cũ khi reset.
    v.override_text_color = if p.custom_text { Some(p.text) } else { None };
    v.widgets.noninteractive.fg_stroke.color = p.text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.corner_radius = 10.0.into();

    v.widgets.inactive.bg_fill = p.widget_bg;
    v.widgets.inactive.weak_bg_fill = p.widget_bg;
    v.widgets.inactive.fg_stroke.color = p.text;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.corner_radius = 10.0.into();

    v.widgets.hovered.bg_fill = p.widget_hover;
    v.widgets.hovered.weak_bg_fill = p.widget_hover;
    v.widgets.hovered.fg_stroke.color = p.text;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.hovered.corner_radius = 10.0.into();

    // Giữ fg_stroke của widgets.active là p.text vì egui dùng nó cho Visuals::strong_text_color()
    // (mọi tiêu đề RichText::strong()). Các nút accent đã tự gán màu chữ p.accent_fg riêng.
    v.widgets.active.bg_fill = p.accent;
    v.widgets.active.weak_bg_fill = p.accent;
    v.widgets.active.fg_stroke.color = p.text;
    v.widgets.active.bg_stroke = Stroke::new(1.5, p.accent);
    v.widgets.active.corner_radius = 10.0.into();

    v.widgets.open.bg_fill = p.widget_hover;
    v.widgets.open.weak_bg_fill = p.widget_hover;
    v.widgets.open.fg_stroke.color = p.text;
    v.widgets.open.corner_radius = 10.0.into();

    v.window_corner_radius = 12.0.into();
    v.menu_corner_radius = 10.0.into();
    v.window_shadow = egui::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if p.is_dark { 130 } else { 42 }),
    };

    ctx.set_theme(if p.is_dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.5));
        s.spacing.interact_size.y = 30.0;
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
    });
}

pub fn card_frame(p: &ThemePalette, active: bool) -> egui::Frame {
    let stroke = if active {
        Stroke::new(2.0, p.accent)
    } else {
        Stroke::new(1.0, p.border)
    };
    egui::Frame::new().fill(p.surface).stroke(stroke).corner_radius(14.0).inner_margin(14.0)
}

pub fn apply_button(p: &ThemePalette, label: &str, current: bool) -> egui::Button<'static> {
    let (fg, bg) = if current { (p.success_fg, p.success_bg) } else { (p.accent_fg, p.accent) };
    egui::Button::new(RichText::new(label).color(fg).strong())
        .fill(bg)
        .stroke(Stroke::NONE)
        .corner_radius(10.0)
        .min_size(egui::vec2(68.0, 28.0))
}

pub fn danger_button(p: &ThemePalette, label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).color(p.danger_fg).strong())
        .fill(p.danger_bg)
        .stroke(Stroke::NONE)
        .corner_radius(10.0)
}

pub fn soft_danger_button(p: &ThemePalette, label: &str) -> egui::Button<'static> {
    let bg = if p.is_dark {
        Color32::from_rgba_unmultiplied(64, 24, 28, 225)
    } else {
        Color32::from_rgba_unmultiplied(254, 232, 232, 240)
    };
    egui::Button::new(RichText::new(label).color(p.danger).strong())
        .fill(bg)
        .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.55)))
        .corner_radius(10.0)
        .min_size(egui::vec2(56.0, 28.0))
}

/// Vẽ biểu tượng điều khiển cửa sổ bằng nét vector sắc nét — không phụ thuộc font hệ thống.
pub fn paint_window_icon(painter: &egui::Painter, rect: egui::Rect, icon: WindowIcon, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.4, color);
    match icon {
        WindowIcon::Minimize => {
            painter.line_segment([egui::pos2(c.x - 5.5, c.y + 0.5), egui::pos2(c.x + 5.5, c.y + 0.5)], s);
        }
        WindowIcon::Maximize => {
            let r = egui::Rect::from_center_size(c, egui::vec2(10.0, 10.0));
            painter.rect_stroke(r, 1.0, s, egui::StrokeKind::Middle);
        }
        WindowIcon::Restore => {
            let front = egui::Rect::from_center_size(c + egui::vec2(-1.2, 1.2), egui::vec2(8.2, 8.2));
            let back_top_left = front.left_top() + egui::vec2(2.4, -2.4);
            let back_top_right = egui::pos2(front.right() + 2.4, back_top_left.y);
            let back_bottom_right = egui::pos2(back_top_right.x, front.bottom() - 2.4);
            painter.line_segment([back_top_left, back_top_right], s);
            painter.line_segment([back_top_right, back_bottom_right], s);
            painter.rect_stroke(front, 0.5, s, egui::StrokeKind::Middle);
        }
        WindowIcon::Close => {
            let d = 4.6;
            painter.line_segment([egui::pos2(c.x - d, c.y - d), egui::pos2(c.x + d, c.y + d)], s);
            painter.line_segment([egui::pos2(c.x + d, c.y - d), egui::pos2(c.x - d, c.y + d)], s);
        }
        WindowIcon::Dismiss => {
            let d = 3.8;
            painter.line_segment([egui::pos2(c.x - d, c.y - d), egui::pos2(c.x + d, c.y + d)], s);
            painter.line_segment([egui::pos2(c.x + d, c.y - d), egui::pos2(c.x - d, c.y + d)], s);
        }
        WindowIcon::Sun => {
            painter.circle_stroke(c, 3.6, s);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = egui::vec2(a.cos(), a.sin());
                painter.line_segment([c + dir * 5.6, c + dir * 7.4], s);
            }
        }
        WindowIcon::Moon => {
            // Hình trăng khuyết vẽ bằng cung polyline mượt.
            let r_outer = 6.2;
            let pts: Vec<egui::Pos2> = (0..=18)
                .map(|i| {
                    let a = -0.7 + (i as f32 / 18.0) * 4.4;
                    c + egui::vec2(a.cos(), a.sin()) * r_outer
                })
                .collect();
            let inner_c = c + egui::vec2(2.6, -2.0);
            let mut full = pts;
            for i in (0..=14).rev() {
                let a = -0.35 + (i as f32 / 14.0) * 3.7;
                full.push(inner_c + egui::vec2(a.cos(), a.sin()) * 4.6);
            }
            painter.add(egui::Shape::closed_line(full, s));
        }
        WindowIcon::Search => {
            let lens = c + egui::vec2(-1.5, -1.5);
            painter.circle_stroke(lens, 4.4, s);
            painter.line_segment(
                [lens + egui::vec2(3.1, 3.1), lens + egui::vec2(6.5, 6.5)],
                Stroke::new(1.6, color),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_theme_modes() {
        assert!(resolve_is_dark(ThemeMode::Dark, Some(egui::Theme::Light)));
        assert!(!resolve_is_dark(ThemeMode::Light, Some(egui::Theme::Dark)));
        assert!(resolve_is_dark(ThemeMode::System, Some(egui::Theme::Dark)));
        assert!(!resolve_is_dark(ThemeMode::System, Some(egui::Theme::Light)));
        assert!(resolve_is_dark(ThemeMode::System, None));
    }

    #[test]
    fn dark_and_light_palettes_have_readable_contrast() {
        let dark = build_palette(true, DEFAULT_BG_COLOR, DEFAULT_TEXT_COLOR, false);
        assert!(dark.is_dark);
        assert!(contrast_ratio(dark.text, dark.bg_opaque) >= 7.0);
        assert!(contrast_ratio(dark.text_muted, dark.bg_opaque) >= 4.5);
        assert!(contrast_ratio(dark.accent_fg, dark.accent) >= 4.5);
        assert!(contrast_ratio(dark.danger_fg, dark.danger_bg) >= 4.5);
        assert!(contrast_ratio(dark.success_fg, dark.success_bg) >= 4.5);

        let light = build_palette(false, DEFAULT_LIGHT_BG_COLOR, DEFAULT_LIGHT_TEXT_COLOR, false);
        assert!(!light.is_dark);
        assert!(contrast_ratio(light.text, light.bg_opaque) >= 7.0);
        assert!(contrast_ratio(light.text_muted, light.bg_opaque) >= 4.5);
        assert!(contrast_ratio(light.accent_fg, light.accent) >= 3.0);
        assert!(contrast_ratio(light.danger_fg, light.danger_bg) >= 4.5);
        assert!(contrast_ratio(light.success_fg, light.success_bg) >= 4.5);
    }

    #[test]
    fn custom_light_bg_switches_surface_polarity() {
        let p = build_palette(true, [250, 250, 252], DEFAULT_TEXT_COLOR, false);
        assert!(p.custom_bg);
        assert!(!p.is_dark);
        assert!(contrast_ratio(p.text, p.bg_opaque) >= 7.0);
    }

    #[test]
    fn applied_visuals_strong_text_is_readable() {
        for (is_dark, bg, fg) in [
            (true, DEFAULT_BG_COLOR, DEFAULT_TEXT_COLOR),
            (false, DEFAULT_LIGHT_BG_COLOR, DEFAULT_LIGHT_TEXT_COLOR),
        ] {
            let ctx = egui::Context::default();
            let p = build_palette(is_dark, bg, fg, false);
            apply_visuals(&ctx, &p);
            let v = ctx.global_style().visuals.clone();
            assert!(
                contrast_ratio(v.strong_text_color(), p.bg_opaque) >= 7.0,
                "strong_text_color {:?} unreadable on {:?} (is_dark={is_dark})",
                v.strong_text_color(),
                p.bg_opaque
            );
            assert!(
                contrast_ratio(v.text_color(), p.bg_opaque) >= 7.0,
                "text_color {:?} unreadable on {:?} (is_dark={is_dark})",
                v.text_color(),
                p.bg_opaque
            );
        }
    }
}
