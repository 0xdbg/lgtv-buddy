use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Rect, Response,
    RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, Vec2, pos2, vec2,
};

pub const BG: Color32 = Color32::from_rgb(12, 17, 26);
pub const SIDEBAR: Color32 = Color32::from_rgb(16, 23, 35);
pub const SURFACE: Color32 = Color32::from_rgb(22, 31, 46);
pub const CONTROL: Color32 = Color32::from_rgb(31, 43, 62);
pub const BORDER: Color32 = Color32::from_rgb(48, 63, 83);
pub const TEXT: Color32 = Color32::from_rgb(236, 243, 250);
pub const MUTED: Color32 = Color32::from_rgb(150, 169, 191);
pub const MINT: Color32 = Color32::from_rgb(112, 235, 199);
pub const DANGER: Color32 = Color32::from_rgb(255, 161, 168);
pub const AMBER: Color32 = Color32::from_rgb(252, 206, 132);

pub fn install(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = SURFACE;
    style.visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    style.visuals.extreme_bg_color = BG;
    style.visuals.selection.bg_fill = Color32::from_rgb(38, 89, 84);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, MINT);
    style.visuals.slider_trailing_fill = true;
    for (widgets, color) in [
        (&mut style.visuals.widgets.inactive, CONTROL),
        (
            &mut style.visuals.widgets.hovered,
            Color32::from_rgb(43, 61, 82),
        ),
        (
            &mut style.visuals.widgets.active,
            Color32::from_rgb(49, 77, 97),
        ),
    ] {
        widgets.bg_fill = color;
        widgets.weak_bg_fill = color;
        widgets.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widgets.fg_stroke = Stroke::new(1.4_f32, TEXT);
        widgets.corner_radius = CornerRadius::same(8);
    }
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, MUTED);
    style.visuals.window_corner_radius = CornerRadius::same(16);
    style.spacing.item_spacing = vec2(8.0, 9.0);
    style.spacing.button_padding = vec2(11.0, 7.0);
    style.spacing.interact_size = vec2(40.0, 34.0);
    for (style_key, size) in [
        (TextStyle::Small, 12.0),
        (TextStyle::Body, 15.0),
        (TextStyle::Button, 14.0),
        (TextStyle::Heading, 23.0),
    ] {
        style
            .text_styles
            .insert(style_key, FontId::proportional(size));
    }
    ctx.set_style(style);
}

pub fn panel(fill: Color32, padding: i8) -> Frame {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(14)
        .inner_margin(Margin::same(padding))
}

pub fn label(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(13.0).color(MUTED));
}

pub fn heading(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).size(19.0).strong());
}

pub fn secondary(ui: &mut Ui, text: &str, width: f32) -> Response {
    ui.add_sized([width, 38.0], egui::Button::new(text))
}

pub fn primary(ui: &mut Ui, text: &str, width: f32) -> Response {
    let response = ui.add_sized(
        [width, 38.0],
        egui::Button::new(RichText::new(text).strong().color(BG))
            .fill(MINT)
            .stroke(Stroke::new(1.0_f32, MINT)),
    );
    if response.hovered() {
        ui.painter().rect_stroke(
            response.rect,
            8,
            Stroke::new(2.0_f32, TEXT),
            StrokeKind::Inside,
        );
    }
    response
}

pub fn icon(ui: &mut Ui, size: f32, background: Color32, ink: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, 9, background);
    monitor(ui, rect.center(), size * 0.53, ink);
}

fn monitor(ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
    let rect = Rect::from_center_size(center - vec2(0.0, size * 0.07), vec2(size, size * 0.65));
    let painter = ui.painter();
    let stroke = Stroke::new((size * 0.06).clamp(1.4, 3.0), color);
    painter.rect_stroke(rect, 3, stroke, StrokeKind::Inside);
    painter.line_segment(
        [
            rect.center_bottom(),
            rect.center_bottom() + vec2(0.0, size * 0.12),
        ],
        stroke,
    );
    let foot = rect.center_bottom() + vec2(0.0, size * 0.13);
    painter.line_segment(
        [foot - vec2(size * 0.20, 0.0), foot + vec2(size * 0.20, 0.0)],
        stroke,
    );
}

pub fn display(ui: &mut Ui, device: &str, address: &str, status: &str, accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 158.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 13, Color32::from_rgb(12, 28, 43));
    let interior = rect.shrink(2.0);
    let mut mesh = egui::Mesh::default();
    const COLS: u32 = 18;
    const ROWS: u32 = 10;
    for row in 0..=ROWS {
        let y = row as f32 / ROWS as f32;
        for col in 0..=COLS {
            let x = col as f32 / COLS as f32;
            let glow = (-((x - 0.85).powi(2) * 8.0 + (y - 0.47).powi(2) * 2.4)).exp();
            mesh.colored_vertex(
                pos2(
                    interior.left() + x * interior.width(),
                    interior.top() + y * interior.height(),
                ),
                Color32::from_rgb(
                    (12.0 + 13.0 * glow) as u8,
                    (28.0 + 45.0 * glow) as u8,
                    (43.0 + 31.0 * glow) as u8,
                ),
            );
            if col < COLS && row < ROWS {
                let start = row * (COLS + 1) + col;
                mesh.add_triangle(start, start + 1, start + COLS + 1);
                mesh.add_triangle(start + 1, start + COLS + 2, start + COLS + 1);
            }
        }
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(rect, 13, Stroke::new(2.0_f32, BORDER), StrokeKind::Inside);

    let left = rect.left() + 21.0;
    let status_pos = pos2(left, rect.top() + 32.0);
    painter.circle_filled(status_pos + vec2(4.0, 0.0), 4.0, accent);
    painter.text(
        status_pos + vec2(16.0, 0.0),
        Align2::LEFT_CENTER,
        status,
        FontId::proportional(14.0),
        accent,
    );
    let max_width = interior.width() * 0.67;
    let max_chars = (max_width / 15.0).floor() as usize;
    let title = if device.chars().count() > max_chars {
        format!(
            "{}…",
            device
                .chars()
                .take(max_chars.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        device.to_owned()
    };
    painter.text(
        pos2(left, rect.top() + 76.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(32.0),
        TEXT,
    );
    painter.text(
        pos2(left, rect.top() + 117.0),
        Align2::LEFT_CENTER,
        address,
        FontId::new(13.0, FontFamily::Monospace),
        MUTED,
    );

    let center = pos2(rect.right() - 69.0, rect.center().y);
    painter.circle_stroke(
        center,
        46.0,
        Stroke::new(1.0_f32, Color32::from_rgb(54, 104, 115)),
    );
    painter.circle_stroke(
        center,
        36.0,
        Stroke::new(1.0_f32, Color32::from_rgb(68, 127, 135)),
    );
    monitor(ui, center, 39.0, accent);
}

pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .inner_margin(Margin::symmetric(8, 4))
        .corner_radius(8)
        .fill(CONTROL)
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(color).strong());
        });
}
