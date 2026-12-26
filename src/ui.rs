use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, Context, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Rounding,
    Sense, Stroke, Vec2,
};

use crate::devices::{DeviceConnection, hidden_virtual_count};
use crate::keys::{ALL_KEYS, PRESET_KEYS, UnlockModifier};
use crate::{AppState, Status};

// Dark slate palette harmonizing with the app icon's blue/teal keyboard.
pub const BG_CANVAS: Color32 = Color32::from_rgb(15, 18, 24);
pub const BG_CARD: Color32 = Color32::from_rgb(23, 28, 38);
pub const BG_INSET: Color32 = Color32::from_rgb(17, 21, 29);
pub const BG_HOVER: Color32 = Color32::from_rgb(31, 38, 52);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(38, 46, 61);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(56, 67, 87);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);
pub const TEXT_DIM: Color32 = Color32::from_rgb(100, 116, 139);

pub const ACCENT_PRIMARY: Color32 = Color32::from_rgb(14, 165, 233);
pub const ACCENT_PRIMARY_HOVER: Color32 = Color32::from_rgb(56, 189, 248);

pub const STATUS_READY: Color32 = Color32::from_rgb(16, 185, 129);
pub const STATUS_LOCKED: Color32 = Color32::from_rgb(239, 68, 68);
pub const STATUS_LOCKED_BTN: Color32 = Color32::from_rgb(220, 38, 38);
pub const STATUS_LOCKED_BTN_HOVER: Color32 = Color32::from_rgb(239, 68, 68);
pub const STATUS_LOCKED_TEXT: Color32 = Color32::from_rgb(252, 165, 165);
pub const STATUS_WARN: Color32 = Color32::from_rgb(245, 158, 11);
pub const STATUS_WARN_TEXT: Color32 = Color32::from_rgb(252, 211, 77);

pub const COPIED_TOAST_DURATION: Duration = Duration::from_millis(2500);

const AUTO_UNLOCK_PRESETS: &[(Option<u64>, &str)] = &[
    (None, "Off"),
    (Some(300), "5m"),
    (Some(900), "15m"),
    (Some(1800), "30m"),
    (Some(3600), "1h"),
];

pub enum UiAction {
    RefreshDevices,
    ToggleVirtualDuplicates,
    PreferenceChanged,
    Lock(PathBuf),
    Unlock,
    CopiedCommand,
}

pub fn configure_style(ctx: &Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_CANVAS;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_INSET;
    visuals.faint_bg_color = BG_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.window_rounding = Rounding::same(12.0);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.menu_rounding = Rounding::same(10.0);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(14, 165, 233, 55);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);

    let rounding = Rounding::same(8.0);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_MUTED);
    visuals.widgets.noninteractive.rounding = rounding;

    visuals.widgets.inactive.bg_fill = BG_INSET;
    visuals.widgets.inactive.weak_bg_fill = BG_INSET;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = rounding;

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = rounding;

    visuals.widgets.active.bg_fill = Color32::from_rgb(36, 45, 62);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(36, 45, 62);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, ACCENT_PRIMARY_HOVER);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.rounding = rounding;

    visuals.widgets.open.bg_fill = BG_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_PRIMARY);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.rounding = rounding;

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.combo_height = 220.0;
    style.spacing.interact_size = Vec2::new(40.0, 26.0);
    ctx.set_style(style);
}

pub fn format_elapsed(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn card_frame() -> Frame {
    Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(12.0))
}

fn paint_padlock(painter: &egui::Painter, rect: Rect, locked: bool, color: Color32) {
    let w = rect.width();
    let h = rect.height();
    let stroke_w = (w * 0.11).max(1.5);

    let body_top = rect.top() + h * 0.44;
    let body_rect = Rect::from_min_max(
        Pos2::new(rect.left() + w * 0.18, body_top),
        Pos2::new(rect.right() - w * 0.18, rect.bottom() - h * 0.10),
    );
    painter.rect_filled(body_rect, Rounding::same(w * 0.14), color);

    let keyhole_center = Pos2::new(body_rect.center().x, body_rect.center().y - h * 0.02);
    let cutout_color = Color32::from_rgba_unmultiplied(15, 18, 24, 190);
    painter.circle_filled(keyhole_center, (w * 0.08).max(1.4), cutout_color);
    painter.line_segment(
        [
            keyhole_center,
            Pos2::new(keyhole_center.x, keyhole_center.y + h * 0.11),
        ],
        Stroke::new((w * 0.06).max(1.2), cutout_color),
    );

    let shackle_half_w = w * 0.21;
    let shackle_cx = if locked {
        rect.center().x
    } else {
        rect.center().x - w * 0.06
    };
    let shackle_top = if locked {
        rect.top() + h * 0.14
    } else {
        rect.top() + h * 0.06
    };
    let left_x = shackle_cx - shackle_half_w;
    let right_x = shackle_cx + shackle_half_w;
    let arch_center_y = shackle_top + shackle_half_w;
    let right_bottom_y = if locked {
        body_top + 1.0
    } else {
        body_top - h * 0.11
    };

    let mut pts = Vec::with_capacity(14);
    pts.push(Pos2::new(left_x, body_top + 1.0));
    pts.push(Pos2::new(left_x, arch_center_y));
    let steps = 8;
    for i in 1..steps {
        let angle = std::f32::consts::PI + (std::f32::consts::PI * (i as f32 / steps as f32));
        pts.push(Pos2::new(
            shackle_cx + shackle_half_w * angle.cos(),
            arch_center_y + shackle_half_w * angle.sin(),
        ));
    }
    pts.push(Pos2::new(right_x, arch_center_y));
    pts.push(Pos2::new(right_x, right_bottom_y));
    painter.add(egui::Shape::line(pts, Stroke::new(stroke_w, color)));
}

fn paint_keyboard_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let body = Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + rect.height() * 0.22),
        Pos2::new(rect.right() - 1.0, rect.bottom() - rect.height() * 0.20),
    );
    painter.rect_stroke(body, Rounding::same(2.5), Stroke::new(1.4_f32, color));

    let key_y1 = body.top() + body.height() * 0.28;
    let key_y2 = body.top() + body.height() * 0.52;
    let cols = 4;
    let pad_x = body.width() * 0.15;
    let usable_w = body.width() - pad_x * 2.0;
    let step = usable_w / (cols as f32);
    for i in 0..cols {
        let x = body.left() + pad_x + step * (i as f32 + 0.5);
        painter.circle_filled(Pos2::new(x, key_y1), 1.0, color);
        painter.circle_filled(Pos2::new(x, key_y2), 1.0, color);
    }

    let bar_y = body.bottom() - body.height() * 0.20;
    painter.line_segment(
        [
            Pos2::new(body.left() + body.width() * 0.26, bar_y),
            Pos2::new(body.right() - body.width() * 0.26, bar_y),
        ],
        Stroke::new(1.3_f32, color),
    );
}

fn paint_key_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let cap = rect.shrink(1.5);
    painter.rect_stroke(cap, Rounding::same(3.0), Stroke::new(1.4_f32, color));
    let inner = cap.shrink(3.2);
    painter.rect_stroke(
        inner,
        Rounding::same(1.5),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150),
        ),
    );
}

fn paint_sliders_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let y1 = rect.top() + rect.height() * 0.30;
    let y2 = rect.top() + rect.height() * 0.70;
    painter.line_segment(
        [
            Pos2::new(rect.left() + 1.5, y1),
            Pos2::new(rect.right() - 1.5, y1),
        ],
        Stroke::new(1.4_f32, color),
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 1.5, y2),
            Pos2::new(rect.right() - 1.5, y2),
        ],
        Stroke::new(1.4_f32, color),
    );
    painter.circle_filled(Pos2::new(rect.left() + rect.width() * 0.65, y1), 2.3, color);
    painter.circle_filled(Pos2::new(rect.left() + rect.width() * 0.35, y2), 2.3, color);
}

fn paint_alert_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.45;
    painter.circle_stroke(center, radius, Stroke::new(1.4_f32, color));
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - radius * 0.48),
            Pos2::new(center.x, center.y + radius * 0.14),
        ],
        Stroke::new(1.6_f32, color),
    );
    painter.circle_filled(Pos2::new(center.x, center.y + radius * 0.44), 1.1, color);
}

enum SectionIcon {
    Keyboard,
    Key,
    Options,
}

fn draw_section_label(ui: &mut egui::Ui, label: &str, icon_kind: SectionIcon) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        match icon_kind {
            SectionIcon::Keyboard => paint_keyboard_icon(ui.painter(), rect, TEXT_DIM),
            SectionIcon::Key => paint_key_icon(ui.painter(), rect, TEXT_DIM),
            SectionIcon::Options => paint_sliders_icon(ui.painter(), rect, TEXT_DIM),
        }
        ui.label(RichText::new(label).size(11.0).strong().color(TEXT_DIM));
    });
}

fn draw_status_pill(ui: &mut egui::Ui, status: &Status, has_devices: bool, time: f64) {
    let (label, dot_color, text_color, bg_color, border_color, dot_alpha) = match status {
        Status::Locked => {
            let pulse = ((time * 3.5).sin() * 0.5 + 0.5) as f32;
            let alpha = (130.0 + pulse * 125.0) as u8;
            (
                "LOCKED",
                STATUS_LOCKED,
                STATUS_LOCKED_TEXT,
                Color32::from_rgba_unmultiplied(239, 68, 68, 28),
                Color32::from_rgba_unmultiplied(239, 68, 68, 110),
                alpha,
            )
        }
        Status::Idle if has_devices => (
            "READY",
            STATUS_READY,
            Color32::from_rgb(110, 231, 183),
            Color32::from_rgba_unmultiplied(16, 185, 129, 32),
            Color32::from_rgba_unmultiplied(16, 185, 129, 90),
            255,
        ),
        Status::Idle => (
            "NO DEVICE",
            STATUS_WARN,
            STATUS_WARN_TEXT,
            Color32::from_rgba_unmultiplied(245, 158, 11, 24),
            Color32::from_rgba_unmultiplied(245, 158, 11, 96),
            255,
        ),
    };

    Frame::none()
        .fill(bg_color)
        .stroke(Stroke::new(1.0_f32, border_color))
        .rounding(Rounding::same(99.0))
        .inner_margin(Margin::symmetric(10.0, 5.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                let c = Color32::from_rgba_unmultiplied(
                    dot_color.r(),
                    dot_color.g(),
                    dot_color.b(),
                    dot_alpha,
                );
                ui.painter().circle_filled(dot_rect.center(), 3.6, c);
                ui.label(RichText::new(label).size(10.5).strong().color(text_color));
            });
        });
}

fn draw_connection_badge(ui: &mut egui::Ui, connection: DeviceConnection) {
    let (bg, border, text) = match connection {
        DeviceConnection::Usb => (
            Color32::from_rgba_unmultiplied(14, 165, 233, 28),
            Color32::from_rgba_unmultiplied(14, 165, 233, 95),
            Color32::from_rgb(125, 211, 252),
        ),
        DeviceConnection::Bluetooth => (
            Color32::from_rgba_unmultiplied(99, 102, 241, 32),
            Color32::from_rgba_unmultiplied(99, 102, 241, 100),
            Color32::from_rgb(165, 180, 252),
        ),
        DeviceConnection::Internal => (
            Color32::from_rgba_unmultiplied(16, 185, 129, 26),
            Color32::from_rgba_unmultiplied(16, 185, 129, 90),
            Color32::from_rgb(110, 231, 183),
        ),
        DeviceConnection::Virtual => (
            Color32::from_rgba_unmultiplied(245, 158, 11, 24),
            Color32::from_rgba_unmultiplied(245, 158, 11, 88),
            STATUS_WARN_TEXT,
        ),
        DeviceConnection::Other => (
            Color32::from_rgba_unmultiplied(148, 163, 184, 24),
            Color32::from_rgba_unmultiplied(148, 163, 184, 80),
            TEXT_MUTED,
        ),
    };

    Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(6.0, 1.5))
        .show(ui, |ui| {
            ui.label(
                RichText::new(connection.badge())
                    .size(10.0)
                    .strong()
                    .color(text),
            );
        });
}

fn draw_pill_button(ui: &mut egui::Ui, label: &str, selected: bool, min_w: f32) -> egui::Response {
    let fill = if selected {
        Color32::from_rgba_unmultiplied(14, 165, 233, 45)
    } else {
        BG_INSET
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, ACCENT_PRIMARY)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };
    let text_color = if selected {
        Color32::from_rgb(125, 211, 252)
    } else {
        TEXT_MUTED
    };

    ui.add(
        egui::Button::new(RichText::new(label).size(11.0).strong().color(text_color))
            .fill(fill)
            .stroke(stroke)
            .min_size(Vec2::new(min_w, 24.0))
            .rounding(Rounding::same(6.0)),
    )
}

fn draw_keycap(ui: &mut egui::Ui, label: &str) {
    Frame::none()
        .fill(BG_INSET)
        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(8.0, 3.5))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .size(12.0)
                    .strong()
                    .monospace()
                    .color(TEXT_PRIMARY),
            );
        });
}

fn draw_stat_tile(ui: &mut egui::Ui, width: f32, caption: &str, value: &str) {
    Frame::none()
        .fill(BG_INSET)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width((width - 26.0).max(60.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new(caption).size(10.0).strong().color(TEXT_DIM));
                ui.label(
                    RichText::new(value)
                        .size(18.0)
                        .strong()
                        .monospace()
                        .color(TEXT_PRIMARY),
                );
            });
        });
}

fn draw_action_button(
    ui: &mut egui::Ui,
    label: &str,
    locked_icon: bool,
    enabled: bool,
    height: f32,
    fill: Color32,
    hover_fill: Color32,
) -> egui::Response {
    let size = Vec2::new(ui.available_width(), height);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);

    let bg = if !enabled {
        Color32::from_rgb(33, 40, 52)
    } else if response.is_pointer_button_down_on() {
        fill.linear_multiply(0.88)
    } else if response.hovered() {
        hover_fill
    } else {
        fill
    };
    let fg = if enabled { Color32::WHITE } else { TEXT_DIM };

    ui.painter().rect_filled(rect, Rounding::same(10.0), bg);
    if !enabled {
        ui.painter().rect_stroke(
            rect,
            Rounding::same(10.0),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
    }

    let font_id = FontId::new(15.0, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font_id, fg);
    let icon_size = 18.0;
    let gap = 9.0;
    let total_w = icon_size + gap + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;

    let icon_rect = Rect::from_center_size(
        Pos2::new(start_x + icon_size * 0.5, rect.center().y),
        Vec2::splat(icon_size),
    );
    paint_padlock(ui.painter(), icon_rect, locked_icon, fg);

    let text_pos = Pos2::new(start_x + icon_size + gap, rect.center().y);
    ui.painter().galley(
        Pos2::new(text_pos.x, text_pos.y - galley.size().y * 0.5),
        galley,
    );

    response
}

pub fn render_ui(
    ctx: &Context,
    state: &mut AppState,
    app_icon: &egui::TextureHandle,
    copied_at: Option<Instant>,
) -> Option<UiAction> {
    let mut action = None;
    let is_idle = state.status == Status::Idle;
    let has_devices = !state.devices.is_empty();
    let time = ctx.input(|i| i.time);

    egui::CentralPanel::default()
        .frame(Frame::none().fill(BG_CANVAS).inner_margin(Margin::same(16.0)))
        .show(ctx, |ui| {
            // ── Header ──────────────────────────────────────────────
            ui.horizontal(|ui| {
                Frame::none()
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(11.0))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Image::new((app_icon.id(), Vec2::splat(48.0)))
                                .rounding(Rounding::same(11.0)),
                        );
                    });

                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new("Keyboard Locker")
                            .size(18.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new(format!(
                            "System-level evdev lock  ·  v{}",
                            env!("CARGO_PKG_VERSION")
                        ))
                        .size(11.5)
                        .color(TEXT_MUTED),
                    );
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    draw_status_pill(ui, &state.status, has_devices, time);
                });
            });

            ui.add_space(10.0);
            let (divider_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter()
                .rect_filled(divider_rect, Rounding::ZERO, BORDER_SUBTLE);
            ui.add_space(10.0);

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // ── Dismissible Error Banner ────────────────────────
                    if let Some(err) = state.error_msg.clone() {
                        Frame::none()
                            .fill(Color32::from_rgba_unmultiplied(239, 68, 68, 22))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(239, 68, 68, 100),
                            ))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(Margin::symmetric(12.0, 9.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (icon_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                    paint_alert_icon(ui.painter(), icon_rect, STATUS_LOCKED_TEXT);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(err)
                                                .size(12.0)
                                                .color(STATUS_LOCKED_TEXT),
                                        )
                                        .wrap(true),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let dismiss = ui.add(
                                            egui::Button::new(
                                                RichText::new("X")
                                                    .size(11.0)
                                                    .strong()
                                                    .color(STATUS_LOCKED_TEXT),
                                            )
                                            .frame(false),
                                        );
                                        if dismiss.clicked() {
                                            state.error_msg = None;
                                        }
                                    });
                                });
                            });
                        ui.add_space(10.0);
                    }

                    if is_idle {
                        // ── Card 1: Keyboard Device ─────────────────────
                        let hidden_virtual = hidden_virtual_count(&state.all_devices, &state.devices);
                        let has_any_virtual = state
                            .all_devices
                            .iter()
                            .any(|d| d.connection.is_virtual());

                        card_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                draw_section_label(ui, "KEYBOARD DEVICE", SectionIcon::Keyboard);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let refresh = ui.add(
                                        egui::Button::new(RichText::new("Refresh").size(11.0))
                                            .min_size(Vec2::new(58.0, 22.0))
                                            .rounding(Rounding::same(6.0)),
                                    );
                                    if refresh.clicked() {
                                        action = Some(UiAction::RefreshDevices);
                                    }

                                    if hidden_virtual > 0 {
                                        let label = format!("+{hidden_virtual} virtual");
                                        let btn = ui.add(
                                            egui::Button::new(
                                                RichText::new(label).size(10.5).color(TEXT_MUTED),
                                            )
                                            .fill(BG_INSET)
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .min_size(Vec2::new(54.0, 22.0))
                                            .rounding(Rounding::same(6.0)),
                                        );
                                        if btn
                                            .on_hover_text("Show duplicate virtual keyboard nodes")
                                            .clicked()
                                        {
                                            action = Some(UiAction::ToggleVirtualDuplicates);
                                        }
                                    } else if !state.hide_virtual_duplicates && has_any_virtual {
                                        let btn = ui.add(
                                            egui::Button::new(
                                                RichText::new("Hide virtual")
                                                    .size(10.5)
                                                    .color(Color32::from_rgb(125, 211, 252)),
                                            )
                                            .fill(Color32::from_rgba_unmultiplied(14, 165, 233, 28))
                                            .stroke(Stroke::new(1.0_f32, ACCENT_PRIMARY))
                                            .min_size(Vec2::new(66.0, 22.0))
                                            .rounding(Rounding::same(6.0)),
                                        );
                                        if btn.clicked() {
                                            action = Some(UiAction::ToggleVirtualDuplicates);
                                        }
                                    }
                                });
                            });

                            ui.add_space(8.0);

                            if state.devices.is_empty() {
                                let user =
                                    std::env::var("USER").unwrap_or_else(|_| "user".to_string());
                                let cmd = format!("sudo usermod -aG input {user}");
                                let recently_copied = copied_at
                                    .map(|t| t.elapsed() < COPIED_TOAST_DURATION)
                                    .unwrap_or(false);

                                Frame::none()
                                    .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 18))
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(245, 158, 11, 75),
                                    ))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::same(10.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let (icon_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(16.0),
                                                Sense::hover(),
                                            );
                                            paint_alert_icon(
                                                ui.painter(),
                                                icon_rect,
                                                STATUS_WARN_TEXT,
                                            );
                                            ui.label(
                                                RichText::new("No keyboards detected")
                                                    .size(12.5)
                                                    .strong()
                                                    .color(STATUS_WARN_TEXT),
                                            );
                                        });
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(
                                                    "Add your user to the 'input' group and reboot so Keyboard Locker can read /dev/input.",
                                                )
                                                .size(11.5)
                                                .color(TEXT_MUTED),
                                            )
                                            .wrap(true),
                                        );
                                        ui.add_space(8.0);
                                        Frame::none()
                                            .fill(BG_INSET)
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(Margin::symmetric(8.0, 5.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        RichText::new(&cmd)
                                                            .size(11.0)
                                                            .monospace()
                                                            .color(TEXT_PRIMARY),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            let btn_label = if recently_copied {
                                                                RichText::new("Copied!")
                                                                    .size(11.0)
                                                                    .strong()
                                                                    .color(STATUS_READY)
                                                            } else {
                                                                RichText::new("Copy")
                                                                    .size(11.0)
                                                                    .color(TEXT_PRIMARY)
                                                            };
                                                            let copy_btn = ui.add(
                                                                egui::Button::new(btn_label)
                                                                    .min_size(Vec2::new(50.0, 22.0))
                                                                    .rounding(Rounding::same(5.0)),
                                                            );
                                                            if copy_btn.clicked() {
                                                                ui.output_mut(|o| {
                                                                    o.copied_text = cmd.clone();
                                                                });
                                                                action =
                                                                    Some(UiAction::CopiedCommand);
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                    });
                            } else {
                                let devices = state.devices.clone();
                                let selected_device = devices
                                    .iter()
                                    .find(|d| Some(&d.path) == state.selected_device.as_ref());
                                let selected_text = selected_device
                                    .map(|d| d.name.as_str())
                                    .unwrap_or("Select a keyboard")
                                    .to_string();
                                let selected_meta = selected_device
                                    .map(|d| (d.connection, d.path.display().to_string()));
                                let prev_selected = state.selected_device.clone();

                                egui::ComboBox::from_id_source("device_selector")
                                    .selected_text(selected_text)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for dev in &devices {
                                            let entry = format!(
                                                "[{}] {}  —  {}",
                                                dev.connection.badge(),
                                                dev.name,
                                                dev.path.display()
                                            );
                                            ui.selectable_value(
                                                &mut state.selected_device,
                                                Some(dev.path.clone()),
                                                entry,
                                            );
                                        }
                                    });

                                if state.selected_device != prev_selected {
                                    action = Some(UiAction::PreferenceChanged);
                                }

                                if let Some((conn, path)) = selected_meta {
                                    ui.add_space(5.0);
                                    ui.horizontal(|ui| {
                                        draw_connection_badge(ui, conn);
                                        ui.label(
                                            RichText::new(path)
                                                .size(11.0)
                                                .monospace()
                                                .color(TEXT_DIM),
                                        );
                                    });
                                }
                            }
                        });

                        ui.add_space(10.0);

                        // ── Card 2: Unlock Shortcut ─────────────────────
                        card_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                draw_section_label(ui, "UNLOCK SHORTCUT", SectionIcon::Key);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for modifier in UnlockModifier::ALL.into_iter().rev() {
                                        let selected = state.unlock_modifier == modifier;
                                        if draw_pill_button(
                                            ui,
                                            modifier.compact_label(),
                                            selected,
                                            42.0,
                                        )
                                        .clicked()
                                            && !selected
                                        {
                                            state.unlock_modifier = modifier;
                                            action = Some(UiAction::PreferenceChanged);
                                        }
                                    }
                                });
                            });

                            ui.add_space(8.0);

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                for cap in state.unlock_modifier.keycaps() {
                                    draw_keycap(ui, cap);
                                    ui.label(
                                        RichText::new("+").size(13.0).strong().color(TEXT_MUTED),
                                    );
                                }

                                let prev_key = state.unlock_key;
                                egui::ComboBox::from_id_source("unlock_key_selector")
                                    .selected_text(
                                        RichText::new(state.unlock_key.label)
                                            .size(12.5)
                                            .strong()
                                            .monospace(),
                                    )
                                    .width(66.0)
                                    .show_ui(ui, |ui| {
                                        for &k in ALL_KEYS {
                                            ui.selectable_value(
                                                &mut state.unlock_key,
                                                k,
                                                RichText::new(k.label).monospace(),
                                            );
                                        }
                                    });
                                if state.unlock_key != prev_key {
                                    action = Some(UiAction::PreferenceChanged);
                                }

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for preset in PRESET_KEYS.iter().rev() {
                                        let selected = state.unlock_key == *preset;
                                        if draw_pill_button(ui, preset.label, selected, 34.0)
                                            .clicked()
                                            && !selected
                                        {
                                            state.unlock_key = *preset;
                                            action = Some(UiAction::PreferenceChanged);
                                        }
                                    }
                                });
                            });

                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "Press {} anytime to release the keyboard.",
                                    state.shortcut_label()
                                ))
                                .size(11.0)
                                .color(TEXT_DIM),
                            );
                        });

                        ui.add_space(10.0);

                        // ── Card 3: Options ─────────────────────────────
                        card_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                draw_section_label(ui, "OPTIONS", SectionIcon::Options);
                            });

                            ui.add_space(8.0);

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Auto-unlock timer")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for &(secs, label) in AUTO_UNLOCK_PRESETS.iter().rev() {
                                        let selected = state.auto_unlock_secs == secs;
                                        if draw_pill_button(ui, label, selected, 36.0).clicked()
                                            && !selected
                                        {
                                            state.auto_unlock_secs = secs;
                                            action = Some(UiAction::PreferenceChanged);
                                        }
                                    }
                                });
                            });

                            ui.add_space(6.0);

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Desktop notifications")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let on = state.notifications_enabled;
                                    let label = if on { "On" } else { "Off" };
                                    if draw_pill_button(ui, label, on, 44.0).clicked() {
                                        state.notifications_enabled = !on;
                                        action = Some(UiAction::PreferenceChanged);
                                    }
                                });
                            });
                        });

                        ui.add_space(12.0);

                        // ── Idle Primary Action ─────────────────────────
                        let can_lock = state.selected_device.is_some();
                        let lock_resp = draw_action_button(
                            ui,
                            "Lock Keyboard",
                            true,
                            can_lock,
                            46.0,
                            ACCENT_PRIMARY,
                            ACCENT_PRIMARY_HOVER,
                        );
                        if lock_resp.clicked()
                            && can_lock
                            && let Some(path) = state.selected_device.clone()
                        {
                            action = Some(UiAction::Lock(path));
                        }

                        ui.add_space(6.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(
                                    "Mouse clicks remain active — unlock via shortcut, button, or tray.",
                                )
                                .size(11.0)
                                .color(TEXT_DIM),
                            );
                        });
                    } else {
                        // ── Focused Locked View ─────────────────────────
                        let selected_device = state.selected_device_info();
                        let locked_device_name = selected_device
                            .map(|d| d.name.as_str())
                            .unwrap_or("Selected keyboard")
                            .to_string();
                        let locked_device_conn = selected_device.map(|d| d.connection);
                        let locked_device_path = selected_device
                            .map(|d| d.path.display().to_string())
                            .or_else(|| {
                                state
                                    .selected_device
                                    .as_ref()
                                    .map(|p| p.display().to_string())
                            });
                        let elapsed_secs = state
                            .locked_since
                            .map(|t| t.elapsed().as_secs())
                            .unwrap_or(0);
                        let elapsed_text = format_elapsed(elapsed_secs);
                        let blocked_text = state.blocked_key_count.to_string();

                        Frame::none()
                            .fill(Color32::from_rgba_unmultiplied(239, 68, 68, 22))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(239, 68, 68, 105),
                            ))
                            .rounding(Rounding::same(12.0))
                            .inner_margin(Margin::same(16.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());

                                ui.horizontal(|ui| {
                                    let (badge_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        badge_rect.center(),
                                        20.0,
                                        Color32::from_rgba_unmultiplied(239, 68, 68, 42),
                                    );
                                    let icon_rect = Rect::from_center_size(
                                        badge_rect.center(),
                                        Vec2::splat(20.0),
                                    );
                                    paint_padlock(
                                        ui.painter(),
                                        icon_rect,
                                        true,
                                        STATUS_LOCKED_TEXT,
                                    );

                                    ui.add_space(6.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        ui.label(
                                            RichText::new("Keyboard Locked")
                                                .size(17.0)
                                                .strong()
                                                .color(STATUS_LOCKED_TEXT),
                                        );
                                        ui.label(
                                            RichText::new(locked_device_name)
                                                .size(12.5)
                                                .color(TEXT_PRIMARY),
                                        );
                                        ui.horizontal(|ui| {
                                            if let Some(conn) = locked_device_conn {
                                                draw_connection_badge(ui, conn);
                                            }
                                            if let Some(path) = locked_device_path {
                                                ui.label(
                                                    RichText::new(path)
                                                        .size(11.0)
                                                        .monospace()
                                                        .color(TEXT_MUTED),
                                                );
                                            }
                                        });
                                    });
                                });

                                ui.add_space(14.0);

                                let tile_gap = 8.0;
                                let tile_width = (ui.available_width() - tile_gap) * 0.5;
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = tile_gap;
                                    draw_stat_tile(ui, tile_width, "DURATION", &elapsed_text);
                                    draw_stat_tile(ui, tile_width, "KEYS BLOCKED", &blocked_text);
                                });

                                // Optional auto-unlock countdown + progress bar
                                if let (Some(deadline), Some(total_secs)) =
                                    (state.unlock_deadline, state.auto_unlock_secs)
                                {
                                    ui.add_space(10.0);
                                    let remaining =
                                        deadline.saturating_duration_since(Instant::now());
                                    let remaining_secs = remaining.as_secs();
                                    let progress = if total_secs > 0 {
                                        (1.0 - (remaining.as_secs_f32() / total_secs as f32))
                                            .clamp(0.0, 1.0)
                                    } else {
                                        1.0
                                    };

                                    Frame::none()
                                        .fill(BG_INSET)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .rounding(Rounding::same(8.0))
                                        .inner_margin(Margin::symmetric(12.0, 8.0))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new("AUTO-UNLOCK")
                                                        .size(10.0)
                                                        .strong()
                                                        .color(TEXT_DIM),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(format_elapsed(
                                                                remaining_secs,
                                                            ))
                                                            .size(12.0)
                                                            .strong()
                                                            .monospace()
                                                            .color(Color32::from_rgb(
                                                                125, 211, 252,
                                                            )),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(5.0);
                                            let bar_w = ui.available_width();
                                            let (bar_rect, _) = ui.allocate_exact_size(
                                                Vec2::new(bar_w, 5.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                bar_rect,
                                                Rounding::same(3.0),
                                                Color32::from_rgb(30, 38, 52),
                                            );
                                            let fill_rect = Rect::from_min_size(
                                                bar_rect.min,
                                                Vec2::new(bar_w * progress, 5.0),
                                            );
                                            ui.painter().rect_filled(
                                                fill_rect,
                                                Rounding::same(3.0),
                                                ACCENT_PRIMARY,
                                            );
                                        });
                                }

                                ui.add_space(12.0);

                                // Centered shortcut reminder inside an inset pill
                                Frame::none()
                                    .fill(BG_INSET)
                                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::symmetric(12.0, 9.0))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let keycaps = state.unlock_modifier.keycaps();
                                        let approx_w = 135.0
                                            + (keycaps.len() as f32 * 56.0)
                                            + (state.unlock_key.label.len() as f32 * 8.0);
                                        ui.horizontal(|ui| {
                                            let pad = ((ui.available_width() - approx_w) * 0.5)
                                                .max(0.0);
                                            ui.add_space(pad);
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            ui.label(
                                                RichText::new("Press")
                                                    .size(12.0)
                                                    .color(TEXT_MUTED),
                                            );
                                            for cap in keycaps {
                                                draw_keycap(ui, cap);
                                                ui.label(
                                                    RichText::new("+")
                                                        .size(12.0)
                                                        .color(TEXT_MUTED),
                                                );
                                            }
                                            draw_keycap(ui, state.unlock_key.label);
                                            ui.label(
                                                RichText::new("to unlock")
                                                    .size(12.0)
                                                    .color(TEXT_MUTED),
                                            );
                                        });
                                    });

                                ui.add_space(14.0);

                                let unlock_resp = draw_action_button(
                                    ui,
                                    "Unlock Keyboard",
                                    false,
                                    true,
                                    46.0,
                                    STATUS_LOCKED_BTN,
                                    STATUS_LOCKED_BTN_HOVER,
                                );
                                if unlock_resp.clicked() {
                                    action = Some(UiAction::Unlock);
                                }
                            });
                    }
                });
        });

    action
}
