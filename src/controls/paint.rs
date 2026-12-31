use super::{Control, Options};
use egui::epaint::{
    CornerRadiusF32, Mesh, PathStroke,
    tessellator::{Path, path},
};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};

pub(super) const MUTED: Color32 = rgb(0xa1a9ba);

pub(super) const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub(super) fn tint(opts: &Options, i: usize) -> Color32 {
    const TINTS: [u32; 10] = [
        0x4feac5, 0x47e4dd, 0x4dd9f5, 0x5ccaff, 0x76b1ff, 0x889fff, 0xa38aff, 0xb58cff, 0xce8bff,
        0xe696ee,
    ];
    if opts.theme == 0 {
        rgb(TINTS[i])
    } else {
        opts.accent()
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub(super) fn signed(n: i32) -> String {
    match n {
        0 => "0".into(),
        1.. => format!("+{n}"),
        _ => format!("−{}", -n),
    }
}

fn font(size: f32, bold: bool) -> FontId {
    if bold {
        FontId::new(size, FontFamily::Name("bold".into()))
    } else {
        FontId::proportional(size)
    }
}

pub(super) fn label(
    p: &Painter,
    at: Pos2,
    text: impl ToString,
    size: f32,
    color: Color32,
    bold: bool,
) {
    p.text(at, Align2::CENTER_CENTER, text, font(size, bold), color);
}

// Color the tessellated convex fill, retaining its anti-aliased perimeter.
pub(super) fn gradient(p: &Painter, area: Rect, radius: f32, top: Color32, bottom: Color32) {
    if area.height() <= 0. {
        return;
    }
    let mut mesh = Mesh::default();
    if radius == 0. {
        mesh.add_colored_rect(area, Color32::WHITE);
    } else {
        let mut outline = Path::default();
        if area.width() == area.height() && area.width() == radius * 2. {
            outline.add_circle(area.center(), radius);
        } else {
            let mut points = Vec::new();
            path::rounded_rectangle(&mut points, area, CornerRadiusF32::same(radius));
            outline.add_line_loop(&points);
        }
        outline.fill(1. / p.pixels_per_point(), Color32::WHITE, &mut mesh);
    }
    for v in &mut mesh.vertices {
        let t = ((v.pos.y - area.top()) / area.height()).clamp(0., 1.);
        v.color = top.lerp_to_gamma(bottom, t).gamma_multiply_u8(v.color.a());
    }
    p.add(mesh);
}

pub(super) fn panels(p: &Painter, top: Rect, bottom: Rect, opts: &Options) {
    gradient(p, top, 14., rgb(0x181a1f), rgb(0x101115));
    p.rect_filled(bottom, 14, rgb(0x111318));
    p.rect_filled(rect(73., 411., 905., 1.), 0, rgb(0x252931));
    for db in [12, 0, -12] {
        p.text(
            pos2(36., 402. - db as f32 * 6.),
            Align2::LEFT_TOP,
            signed(db),
            font(12., false),
            MUTED,
        );
    }
    p.text(
        pos2(37., 502.),
        Align2::LEFT_TOP,
        opts.t("Гц"),
        font(12., false),
        MUTED,
    );
}

pub(super) struct FaderView<'a> {
    pub kind: Control,
    pub caption: &'a str,
    pub position: f32,
    pub display: i32,
    pub hover: bool,
}

impl FaderView<'_> {
    pub fn paint(&self, p: &Painter, opts: &Options) {
        let x = self.kind.area().center().x;
        if let Control::Band(i) = self.kind {
            let y = 411. - self.position * 6.;
            let color = tint(opts, i);
            p.rect_filled(rect(x - 2., 337., 4., 148.), 2, rgb(0x363943));
            p.rect_filled(
                rect(x - 2., y.min(411.) - 2., 4., (411. - y).abs() + 4.),
                2,
                color,
            );
            let thumb = if self.hover { color } else { rgb(0xe1e5ef) };
            p.rect_filled(rect(x - 11., y - 5., 22., 10.), 5, thumb);
            label(p, pos2(x, 510.), self.caption, 13., rgb(0xe7ebf4), true);
            label(p, pos2(x, 317.), signed(self.display), 14., color, true);
            return;
        }
        let max = if self.kind == Control::Bass { 24 } else { 48 };
        let center = pos2(x, 155.);
        let fraction = (self.position / max as f32).clamp(0., 1.);
        let accent = opts.accent();
        let shade = match opts.theme {
            0 => rgb(0xa994ff),
            3 => rgb(0xd679ff),
            _ => accent.gamma_multiply_u8(192),
        };
        arc(p, center, 1., rgb(0x292c32), rgb(0x292c32));
        arc(p, center, fraction, accent, shade);
        let marker = point(center, fraction);
        p.circle_filled(marker, 8., Color32::from_white_alpha(48));
        p.circle_filled(marker, if self.hover { 5. } else { 4. }, Color32::WHITE);
        let (top, stroke) = if self.hover {
            (rgb(0x3c404b), rgb(0x8189a0))
        } else {
            (rgb(0x292c33), rgb(0x43464f))
        };
        gradient(
            p,
            Rect::from_center_size(center, Vec2::splat(86.)),
            43.,
            top,
            rgb(0x0b0c10),
        );
        p.circle_stroke(center, 43., (1., stroke));
        label(
            p,
            pos2(x, 147.),
            signed(self.display),
            28.,
            Color32::WHITE,
            true,
        );
        label(p, pos2(x, 173.), opts.t("дБ"), 12., rgb(0xbdc2d7), false);
        label(p, pos2(x - 39., 206.), "0", 11., rgb(0xabb0c8), false);
        label(
            p,
            pos2(x + 39., 206.),
            signed(max),
            11.,
            rgb(0xabb0c8),
            false,
        );
        label(p, pos2(x, 232.), self.caption, 15., rgb(0xf5f6ff), true);
    }
}

fn point(center: Pos2, t: f32) -> Pos2 {
    center + Vec2::angled((137. + 266. * t).to_radians()) * 51.
}

fn arc(p: &Painter, center: Pos2, t: f32, start: Color32, end: Color32) {
    if t <= 0. {
        return;
    }
    let segments = (t * 96.).ceil() as usize;
    let points: Vec<_> = (0..=segments)
        .map(|i| point(center, t * i as f32 / segments as f32))
        .collect();
    // WPF's -55° brush is relative to the bounding box of the swept arc.
    let bounds = Rect::from_points(&points).expand(2.);
    let color = move |pos: Pos2| {
        let uv = (pos - bounds.min) / bounds.size();
        start.lerp_to_gamma(end, (uv.x * 0.57357645 - uv.y * 0.81915206).clamp(0., 1.))
    };
    p.circle_filled(points[0], 2., color(points[0]));
    p.circle_filled(points[segments], 2., color(points[segments]));
    p.add(Shape::line(
        points,
        PathStroke::new_uv(4_f32, move |_, pos| color(pos)),
    ));
}
