//! The original 1080 × 628 WPF canvas, in logical points at the current DPI.
use crate::platform;
use egui::*;
pub const BASE: Color32 = Color32::from_rgb(10, 11, 14);
pub const TILE: Color32 = Color32::from_rgb(34, 37, 45);
pub const MUTED: Color32 = Color32::from_rgb(161, 169, 186);
pub const LIGHT: Color32 = Color32::from_rgb(239, 241, 246);
pub const CLEAR: Color32 = Color32::TRANSPARENT;
pub const SIZE: Vec2 = vec2(1080., 628.);

/// Schedule a timer against the UI clock. egui 0.33 subtracts predicted_dt
/// from every delay, which otherwise turns near deadlines into immediate frames.
pub fn repaint_after(ctx: &Context, delay: std::time::Duration) {
    let prediction = ctx.input(|i| std::time::Duration::from_secs_f32(i.predicted_dt));
    ctx.request_repaint_after(delay + prediction);
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub fn setup(ctx: &Context, reduce_motion: bool) {
    let mut f = FontDefinitions::default();
    let main = FontFamily::Proportional;
    let fallback = f.families[&main].clone();
    let mut register = |family: FontFamily, key: &str, data: FontData| {
        f.font_data.insert(key.into(), data.into());
        let mut names = fallback.clone();
        names.insert(0, key.into());
        f.families.insert(family, names);
    };
    register(
        main,
        "Onest",
        FontData::from_static(include_bytes!("../Onest-Regular.ttf")),
    );
    register(
        bold(12.).family,
        "Onest Bold",
        FontData::from_static(include_bytes!("../Onest-SemiBold.ttf")),
    );
    if let Ok(bytes) = platform::icons() {
        register(
            icon_font(12.).family,
            "Segoe MDL2 Assets",
            FontData::from_owned(bytes),
        );
    } else {
        f.families.insert(icon_font(12.).family, fallback);
    }
    ctx.set_fonts(f);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.style_mut(|s| {
        s.visuals = Visuals::dark();
        s.visuals.disabled_alpha = 1.;
        s.visuals.panel_fill = BASE;
        s.interaction.selectable_labels = false;
        s.animation_time = if reduce_motion { 0. } else { 0.13 };
    });
}

pub fn mark(p: &Painter, x: f32, y: f32, size: f32, phase: Option<f32>) {
    let scale = size / 64.;
    let width = scale * if size <= 24. { 7.2 } else { 6.5 };
    let pts = [
        (6., 34.),
        (12., 34.),
        (14.3, 32.2),
        (22., 11.),
        (25.5, 47.),
        (38.5, 17.),
        (42., 53.),
        (49.7, 31.8),
        (52., 30.),
        (58., 30.),
    ];
    let shades = [
        Color32::from_rgb(255, 157, 206),
        Color32::from_rgb(255, 87, 173),
        Color32::from_rgb(206, 82, 245),
        Color32::from_rgb(145, 90, 255),
    ];
    let mut prev = None;
    for &(u, v) in &pts {
        let amplitude = phase.map_or(1., |t| {
            0.76 + 0.38 * (std::f32::consts::TAU * (t - 0.5 - (u - 32.) / 96.)).cos()
        });
        let point = pos2(x + u * scale, y + (32. + (v - 32.) * amplitude) * scale);
        let grad: f32 = ((u * 0.58 + v * 0.82 - 16.) / 58. * 3.0_f32).clamp(0., 2.999);
        let c = shades[grad as usize].lerp_to_gamma(shades[grad as usize + 1], grad.fract());
        if let Some((start, color)) = prev {
            let start: Pos2 = start;
            let color: Color32 = color;
            let d = (point - start).normalized().rot90() * width * 0.5;
            let mut mesh = Mesh::default();
            for (a, b) in [
                (start - d, color),
                (start + d, color),
                (point - d, c),
                (point + d, c),
            ] {
                mesh.colored_vertex(a, b);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            p.add(mesh);
        }
        p.circle_filled(point, width / 2., c);
        prev = Some((point, c));
    }
}
pub fn label(ui: &Ui, x: f32, cy: f32, text: &str, size: f32, color: Color32, strong: bool) {
    ui.painter().text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        text,
        if strong {
            bold(size)
        } else {
            FontId::proportional(size)
        },
        color,
    );
}
pub fn text_block(ui: &Ui, x: f32, y: f32, width: f32, text: &str, size: f32, color: Color32) {
    let p = ui.painter();
    let g = p.layout(text.to_owned(), FontId::proportional(size), color, width);
    p.galley(pos2(x, y), g, color);
}
pub fn line(ui: &Ui, area: Rect, text: &str, font: FontId, color: Color32, center: bool) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.replace(['\r', '\n'], " "), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(area.width());
    let p = ui.painter();
    let g = p.layout_job(job);
    let x = if center {
        area.center().x - g.size().x / 2.
    } else {
        area.left()
    };
    p.galley(pos2(x, area.center().y - g.size().y / 2.), g, color);
}
fn button_impl(
    ui: &mut Ui,
    r: Rect,
    text: &str,
    font: FontId,
    bg: Color32,
    fg: Color32,
    tip: &str,
) -> Response {
    // A drawer slides horizontally: identify buttons by their logical order.
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    let response = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            if tip.is_empty() { text } else { tip },
        )
    });
    let target = if response.is_pointer_button_down_on() {
        0.94
    } else if response.hovered() {
        1.055
    } else {
        1.
    };
    let scale =
        ui.ctx()
            .animate_value_with_time(id.with("scale"), target, ui.style().animation_time);
    let area = Rect::from_center_size(r.center(), r.size() * scale);
    let p = ui.painter();
    p.rect_filled(area, 7., bg);
    if response.has_focus() {
        p.rect_stroke(area.expand(2.), 8., (1., MUTED), StrokeKind::Outside);
    }
    line(
        ui,
        area.shrink2(vec2(5., 0.)),
        text,
        FontId::new(font.size * scale, font.family),
        fg,
        true,
    );
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip)
    }
}
pub fn button(ui: &mut Ui, r: Rect, text: &str, bg: Color32, fg: Color32) -> bool {
    button_impl(ui, r, text, bold(13.), bg, fg, "").clicked()
}
pub fn icon(ui: &mut Ui, x: f32, y: f32, glyph: &str, size: f32, tip: &str, bg: Color32) -> bool {
    button_impl(
        ui,
        rect(x, y, 40., 40.),
        glyph,
        icon_font(size),
        bg,
        if bg == CLEAR { LIGHT } else { BASE },
        tip,
    )
    .clicked()
}
