use super::paint::{gradient, label, rect, rgb, signed, tint};
use super::{Mix, Options};
use egui::epaint::{Mesh, Vertex, tessellator::Path};
use egui::{Color32, Painter, Vec2, pos2, vec2};
use std::sync::Arc;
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
                self.cache = None;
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
            crate::art::repaint_after(p.ctx(), Duration::from_secs_f64(TICK - remainder));
        }
        if !active {
            self.cache = None;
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
        let cache = self.cache.as_mut().unwrap();
        p.add(cache.frame(&self.bins, count, step));
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Bar {
    height: usize,
    top: f32,
    halo: bool,
}

// The matrix has only 28 distinct column shapes. Cache their tessellation,
// including the translucent reflections and highlighted top row.
struct Columns {
    key: (usize, bool, f32),
    columns: [Mesh; ROWS + 1],
    halo: Mesh,
    cap: Mesh,
    bars: [Option<Bar>; 80],
    mesh: Arc<Mesh>,
}

impl Columns {
    fn frame(&mut self, bins: &[Bin; 40], count: usize, step: f32) -> Arc<Mesh> {
        let dots = self.key.1;
        let mut bars = [None; 80];
        let mut vertices = 0;
        let mut indices = 0;
        let mut include = |part: &Mesh| {
            vertices += part.vertices.len();
            indices += part.indices.len();
        };
        for (i, bar) in bars[..count].iter_mut().enumerate() {
            let index = if dots { i / 2 } else { i };
            let Bin {
                mut level,
                mut peak,
                ..
            } = bins[index];
            if dots && i % 2 == 1 {
                let right = bins[(index + 1).min(39)];
                level = (level + right.level) * 0.5;
                peak = (peak + right.peak) * 0.5;
            }
            let height = (level * ROWS as f32).round_ties_even() as usize;
            if height == 0 && peak < 0.04 {
                continue;
            }
            let halo = !dots && level > 0.48;
            let top = (peak * ROWS as f32).round_ties_even() * 5. + 4.;
            *bar = Some(Bar { height, top, halo });
            include(&self.columns[height]);
            if halo {
                include(&self.halo);
            }
            include(&self.cap);
        }

        // Different samples can still produce exactly the same visible rows.
        if self.bars == bars {
            return self.mesh.clone();
        }
        self.bars = bars;
        // If egui still owns the previous frame, start fresh without copying it.
        if Arc::get_mut(&mut self.mesh).is_none() {
            self.mesh = Arc::default();
        }
        let mesh = Arc::get_mut(&mut self.mesh).unwrap();
        reset_buffer(&mut mesh.vertices, vertices);
        reset_buffer(&mut mesh.indices, indices);
        for (i, bar) in bars[..count].iter().enumerate() {
            let Some(bar) = bar else { continue };
            let origin = vec2(240. + step * i as f32, FLOOR);
            append(mesh, &self.columns[bar.height], origin);
            if bar.halo {
                append(mesh, &self.halo, origin - vec2(0., bar.height as f32 * 5.));
            }
            append(mesh, &self.cap, origin - vec2(0., bar.top));
        }
        self.mesh.clone()
    }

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
            mesh.vertices.shrink_to_fit();
            mesh.indices.shrink_to_fit();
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
            bars: [None; 80],
            mesh: Arc::default(),
        }
    }
}

// Keep reusable storage for nearby heights, but release large buffers on fade-out.
fn reset_buffer<T>(buffer: &mut Vec<T>, len: usize) {
    if buffer.capacity() < len || buffer.capacity() > 2 * len {
        *buffer = Vec::with_capacity(len);
    } else {
        buffer.clear();
    }
}

fn append(dest: &mut Mesh, src: &Mesh, offset: Vec2) {
    let first = dest.vertices.len() as u32;
    dest.indices.extend(src.indices.iter().map(|i| i + first));
    dest.vertices.extend(src.vertices.iter().map(|&v| Vertex {
        pos: v.pos + offset,
        ..v
    }));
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
    fn switching_to_graph_releases_the_dot_mesh() {
        let ctx = egui::Context::default();
        crate::art::setup(&ctx, true);
        let mut analyzer = Analyzer::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let painter = ctx.layer_painter(egui::LayerId::background());
            let mut opts = Options {
                visual: 1,
                ..Options::default()
            };
            analyzer.show(&painter, &opts, Mix::default(), [1.; 40]);
            assert!(analyzer.cache.is_some());
            opts.visual = 2;
            analyzer.show(&painter, &opts, Mix::default(), [0.; 40]);
            assert!(analyzer.cache.is_none());
        });
    }

    #[test]
    fn frame_matches_translated_templates_in_draw_order() {
        let mut bins = [Bin::default(); 40];
        bins[0].level = 1.;
        bins[0].peak = 1.;
        bins[39] = bins[0];
        bins[3].peak = 0.04; // Cap only; the two adjacent half-peaks stay hidden.
        for dots in [false, true] {
            let mut cache = Columns::new((0, dots, 1.25), rgb(0x8052ff));
            let mut expected = Mesh::default();
            let mut place = |part: &Mesh, x, y| {
                let mut part = part.clone();
                part.translate(vec2(x, y));
                expected.append(part);
            };
            let mut bar = |x, height: usize, peak: usize| {
                place(&cache.columns[height], x, FLOOR);
                if !dots && height > 0 {
                    place(&cache.halo, x, FLOOR - 5. * height as f32);
                }
                place(&cache.cap, x, FLOOR - 5. * peak as f32 - 4.);
            };
            bar(240., 27, 27);
            if dots {
                bar(247.5, 14, 14); // Interpolated 13.5 rounds to even.
            }
            bar(285., 0, 1);
            if dots {
                bar(817.5, 14, 14);
            }
            bar(825., 27, 27);
            if dots {
                bar(832.5, 27, 27);
            }
            let count = if dots { 80 } else { 40 };
            let actual = cache.frame(&bins, count, 600. / count as f32);
            assert_eq!(*actual, expected);
        }
    }

    #[test]
    fn identical_rows_share_a_frame_until_the_halo_or_peak_changes() {
        let mut cache = Columns::new((3, false, 1.), Options::default().accent());
        let mut bins = [Bin::default(); 40];
        bins[0].level = 0.48;
        bins[0].peak = 0.6;
        let plain = cache.frame(&bins, 40, 15.);
        bins[0].level = 0.479;
        assert!(Arc::ptr_eq(&plain, &cache.frame(&bins, 40, 15.)));

        bins[0].level = 0.481; // Still 13 rows, but above the halo threshold.
        let lit = cache.frame(&bins, 40, 15.);
        assert_eq!(
            lit.vertices.len(),
            plain.vertices.len() + cache.halo.vertices.len()
        );
        bins[0].peak = 0.7;
        let raised = cache.frame(&bins, 40, 15.);
        assert_ne!(raised.vertices.last(), lit.vertices.last());
    }

    #[test]
    fn dot_buffers_fit_a_full_frame_and_are_reused_until_fade_out() {
        let mut cache = Columns::new((0, true, 1.), Color32::WHITE);
        let mut bins = [Bin::default(); 40];
        for bin in &mut bins {
            bin.level = 1.;
            bin.peak = 1.;
        }
        let full = cache.frame(&bins, 80, 7.5);
        assert_eq!(full.vertices.capacity(), full.vertices.len());
        assert_eq!(full.indices.capacity(), full.indices.len());
        let vertices = full.vertices.as_ptr();
        let indices = full.indices.as_ptr();
        drop(full);

        bins[0].level = 0.9;
        let shorter = cache.frame(&bins, 80, 7.5);
        assert_eq!(shorter.vertices.as_ptr(), vertices);
        assert_eq!(shorter.indices.as_ptr(), indices);
        drop(shorter);

        bins.fill(Bin::default());
        let empty = cache.frame(&bins, 80, 7.5);
        assert_eq!(empty.vertices.capacity(), 0);
        assert_eq!(empty.indices.capacity(), 0);
    }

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
