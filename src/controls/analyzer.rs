use super::paint::{gradient, label, rect, rgb, signed, tint};
use super::{Mix, Options};
use egui::epaint::{Mesh, tessellator::Path};
use egui::{Color32, Painter, Vec2, pos2, vec2};
use std::time::Duration;

const TICK: f64 = 0.032;
const ROWS: usize = 27;
const FLOOR: f32 = 222.;

#[derive(Default, Clone, Copy)]
struct Bin {
    level: f32,
    peak: f32,
    hold: u8,
}

impl Bin {
    fn tick(&mut self, sample: f32) {
        let target = ((sample - 0.12) * 1.23).clamp(0., 1.);
        let rate = if target > self.level { 0.72 } else { 0.23 };
        self.level += (target - self.level) * rate;
        if self.level >= self.peak {
            self.peak = self.level;
            self.hold = 5;
        } else if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.peak = self.level.max(self.peak - 0.035);
        }
    }
}

pub(super) struct Analyzer {
    bins: [Bin; 40],
    last: Option<f64>,
    cache: Option<Columns>,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            bins: [Bin::default(); 40],
            last: None,
            cache: None,
        }
    }
}

impl Analyzer {
    pub fn show(&mut self, p: &Painter, opts: &Options, mix: Mix, samples: [f32; 40]) {
        if opts.visual == 2 {
            if self.last.take().is_some() {
                self.bins.fill(Bin::default());
            }
            graph(p, opts, mix);
            return;
        }

        // Mouse input may paint much faster than the analyzer's clock. Advance
        // by whole ticks, keeping the remainder for the next repaint.
        let now = p.ctx().input(|i| i.time);
        let elapsed = self.last.map_or(TICK, |last| (now - last).max(0.));
        let ticks = (elapsed / TICK).floor() as usize;
        for _ in 0..ticks.min(40) {
            for (bin, sample) in self.bins.iter_mut().zip(samples) {
                bin.tick(sample);
            }
        }
        let remainder = elapsed % TICK;
        self.last = Some(now - remainder);

        let dots = opts.visual == 1;
        let count = if dots { 80 } else { 40 };
        let step = 600. / count as f32;
        let active = self.bins.iter().any(|bin| bin.peak > 0.015);
        if active || samples.iter().any(|&sample| sample > 0.12) {
            p.ctx()
                .request_repaint_after(Duration::from_secs_f64(TICK - remainder));
        }
        if !active {
            for i in 0..count {
                let x = 240. + (i as f32 + 0.5) * step;
                if dots {
                    p.circle_filled(pos2(x, FLOOR - 3.), 1.6, rgb(0xe9eaf2).gamma_multiply(0.48));
                } else {
                    p.rect_filled(
                        rect(x - 6., FLOOR - 4., 12., 3.),
                        1,
                        opts.accent().gamma_multiply(0.48),
                    );
                }
            }
            return;
        }

        let key = (opts.theme, dots, p.pixels_per_point());
        if self.cache.as_ref().is_none_or(|cache| cache.key != key) {
            self.cache = Some(Columns::new(key, opts.accent()));
        }
        let cache = self.cache.as_ref().unwrap();
        let mut mesh = Mesh::default();
        for i in 0..count {
            let index = if dots { i / 2 } else { i };
            let Bin {
                mut level,
                mut peak,
                ..
            } = self.bins[index];
            if dots && i % 2 == 1 {
                let right = self.bins[(index + 1).min(39)];
                level = (level + right.level) * 0.5;
                peak = (peak + right.peak) * 0.5;
            }
            let height = (level * ROWS as f32).round_ties_even() as usize;
            if height == 0 && peak < 0.04 {
                continue;
            }
            let origin = vec2(240. + step * i as f32, FLOOR);
            append(&mut mesh, &cache.columns[height], origin);
            if !dots && level > 0.48 {
                append(
                    &mut mesh,
                    &cache.halo,
                    origin - vec2(0., height as f32 * 5.),
                );
            }
            let top = (peak * ROWS as f32).round_ties_even() * 5. + 4.;
            append(&mut mesh, &cache.cap, origin - vec2(0., top));
        }
        p.add(mesh);
    }
}

fn append(dest: &mut Mesh, src: &Mesh, offset: Vec2) {
    let first = dest.vertices.len();
    dest.append_ref(src);
    for v in &mut dest.vertices[first..] {
        v.pos += offset;
    }
}

// The matrix has only 28 distinct column shapes. Cache their tessellation,
// including the translucent reflections and highlighted top row.
struct Columns {
    key: (usize, bool, f32),
    columns: [Mesh; ROWS + 1],
    halo: Mesh,
    cap: Mesh,
}

impl Columns {
    fn new(key: (usize, bool, f32), accent: Color32) -> Self {
        let (theme, dots, scale) = key;
        let (low, mid, high, cap_color) = if dots {
            (rgb(0x656874), rgb(0xe0e1e5), Color32::WHITE, rgb(0xe9eaf2))
        } else if theme == 0 {
            (rgb(0x8052ff), rgb(0x0ee7fd), rgb(0x60ffe1), rgb(0xff72e5))
        } else {
            (
                accent.lerp_to_gamma(Color32::BLACK, 0.6),
                accent,
                accent,
                rgb(0xfff6fd),
            )
        };
        let mut path = Path::default();
        let mut row = |mesh: &mut Mesh, y, height, radius, color| {
            path.clear();
            if dots {
                path.add_circle(pos2(3.75, y), radius);
            } else {
                let r = rect(1.3, y, 12.4, height);
                path.add_line_loop(&[
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                ]);
            }
            path.fill(1. / scale, color, mesh);
        };
        let mut cap = Mesh::default();
        row(&mut cap, 0., 2.1, 1.15, cap_color);
        let columns = std::array::from_fn(|height| {
            let mut mesh = Mesh::default();
            if height > 0 && !dots {
                // The original -90° background brush clamps to its start stop.
                let h = height as f32 * 5. + 14.;
                mesh.add_colored_rect(rect(0., -h, 15., h), accent.gamma_multiply_u8(54));
            }
            for j in 0..height {
                let t = j as f32 / (ROWS - 1) as f32;
                let mut color = if t < 0.36 {
                    low.lerp_to_gamma(mid, t / 0.36)
                } else if t < 0.72 {
                    mid.lerp_to_gamma(high, (t - 0.36) / 0.36)
                } else {
                    high.lerp_to_gamma(Color32::WHITE, (t - 0.72) / 0.28)
                };
                if j + 1 == height {
                    color = color.lerp_to_gamma(Color32::WHITE, 0.48);
                }
                let radius = (1.18 + (height - j) as f32 * 0.25).min(2.28);
                let y = -5. * j as f32 - if dots { 3. } else { 4.6 };
                row(&mut mesh, y, 3.1, radius, color);
                if j < 7 {
                    let fade = 0.28 * (1. - j as f32 / 7.).powi(2);
                    let y = 4. * j as f32 + if dots { 4. } else { 2. };
                    let start = mesh.vertices.len();
                    row(&mut mesh, y, 2.5, 2., color.gamma_multiply(fade));
                    if dots {
                        for v in &mut mesh.vertices[start..] {
                            v.pos.y = y + (v.pos.y - y) * 0.8;
                        }
                    }
                }
            }
            mesh
        });
        let mut halo = Mesh::default();
        let center = pos2(7.5, 0.);
        halo.colored_vertex(center, mid.gamma_multiply_u8(95));
        for i in 0..=32 {
            let angle = i as f32 * std::f32::consts::TAU / 32.;
            halo.colored_vertex(
                center + Vec2::angled(angle) * vec2(24., 16.),
                Color32::TRANSPARENT,
            );
            if i > 0 {
                halo.add_triangle(0, i, i + 1);
            }
        }
        Self {
            key,
            columns,
            halo,
            cap,
        }
    }
}

fn graph(p: &Painter, opts: &Options, mix: Mix) {
    const HZ: [&str; 10] = [
        "31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
    ];
    let ceiling = ((mix.peak() / 12.).ceil() * 12.).max(12.);
    let y = |v: f64| 103. + (120. * (ceiling - v) / (ceiling + 12.)) as f32;
    let grid = rgb(0x252931);
    for i in 0..=4 {
        let value = ceiling - (ceiling + 12.) * i as f64 / 4.;
        let line = if value == 0. { rgb(0x414752) } else { grid };
        let row = y(value);
        p.line_segment([pos2(274., row), pos2(824., row)], (1., line));
        label(
            p,
            pos2(255., row),
            signed(value as i32),
            10.,
            rgb(0x9ba3b6),
            false,
        );
    }
    for (i, caption) in HZ.into_iter().enumerate() {
        let x = 274. + 55. * i as f32;
        p.line_segment([pos2(x, 103.), pos2(x, 223.)], (1., grid));
        label(p, pos2(x + 27.5, 239.), caption, 11., rgb(0xabb4c5), false);
        let level = y(mix.gain_at_band(i));
        let base = y(0.);
        let color = tint(opts, i);
        let bar = rect(x + 4., level.min(base), 47., (level - base).abs());
        gradient(p, bar, 0., color, color.gamma_multiply_u8(50));
        p.rect_filled(rect(x + 4., level - 1., 47., 2.), 0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_holds_for_five_ticks_then_decays_to_silence() {
        let mut bin = Bin::default();
        bin.tick(1.);
        assert_eq!(bin.level, 0.72);
        for _ in 0..5 {
            bin.tick(0.);
            assert_eq!(bin.peak, 0.72);
        }
        bin.tick(0.);
        assert_eq!(bin.peak, 0.72 - 0.035);
        for _ in 0..40 {
            bin.tick(0.12);
        }
        assert!(bin.peak < 0.015);
    }
}
