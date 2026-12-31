//! Shared 40-band analyser for local playback and loopback capture.

use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::f64::consts::TAU;
use std::sync::Arc;

pub struct Spectrum {
    samples: Vec<f32>,
    next: usize,
    window: Vec<f32>,
    bands: Vec<Option<usize>>,
    fft: Arc<dyn Fft<f32>>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Spectrum {
    pub fn new(rate: u32) -> Self {
        // At most 6 Hz between bins, as in the original analyser.
        let size = (rate.div_ceil(6) as usize).max(1024).next_power_of_two();
        let fft = FftPlanner::new().plan_fft_forward(size);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        // rustfft's forward transform is unscaled. Fold the 1/N into the
        // window so that a full-scale, bin-centred sine has magnitude one.
        let window = (0..size)
            .map(|i| (2.0 * (1.0 - (TAU * i as f64 / size as f64).cos()) / size as f64) as f32)
            .collect();
        let bands = (0..size / 2)
            .map(|i| {
                let hz = i as f64 * rate as f64 / size as f64;
                if !(28.66..=20_000.0).contains(&hz) {
                    return None;
                }
                let bar = if hz <= 16_000.0 {
                    20.0 + 4.0 * (hz / 1000.0).log2()
                } else {
                    36.0 + 3.0 * (hz / 16_000.0).log(1.25)
                };
                Some(bar.round_ties_even() as usize)
            })
            .collect();
        Self {
            samples: vec![0.0; size],
            next: 0,
            window,
            bands,
            fft,
            bins: vec![Complex32::default(); size],
            scratch,
        }
    }

    pub fn reset(&mut self) {
        self.samples.fill(0.0);
        self.next = 0;
    }

    pub fn add(&mut self, s: f32) {
        self.samples[self.next] = if s.is_finite() { s } else { 0.0 };
        self.next = (self.next + 1) & (self.samples.len() - 1);
    }

    pub fn levels(&mut self) -> [f32; 40] {
        let (tail, head) = self.samples.split_at(self.next);
        for ((bin, sample), window) in self
            .bins
            .iter_mut()
            .zip(head.iter().chain(tail))
            .zip(&self.window)
        {
            *bin = Complex32::new(sample * window, 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        let mut peaks = [0_f32; 40];
        for (bin, band) in self.bins.iter().zip(&self.bands) {
            if let Some(i) = *band {
                peaks[i] = peaks[i].max(bin.norm_sqr());
            }
        }
        peaks.map(|power| (1.0 + 10.0 * power.log10() / 72.0).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_mapping_and_calibration() {
        for rate in [44100, 48000, 96000, 192000] {
            let mut analyzer = Spectrum::new(rate);
            assert_eq!(analyzer.levels(), [0.0; 40]);
            for i in 0..10 {
                let hz = 31.25 * (1 << i) as f64;
                for j in 0..rate / 2 {
                    analyzer.add(0.5 * (TAU * hz * j as f64 / rate as f64).sin() as f32);
                }
                let bars = analyzer.levels();
                assert_eq!(bars[i * 4], bars.into_iter().fold(0.0, f32::max));
                assert!((0.88..0.93).contains(&bars[i * 4]));
            }
            for j in 0..rate / 2 {
                analyzer.add(2.0 * (TAU * 19800.0 * j as f64 / rate as f64).sin() as f32);
            }
            assert_eq!(analyzer.levels()[39], 1.0);
        }
    }

    #[test]
    fn separated_tones_and_reset() {
        let mut analyzer = Spectrum::new(48000);
        for i in 0..24000 {
            let t = TAU * i as f64 / 48000.0;
            analyzer.add((0.5 * (250.0 * t).sin() + 0.05 * (4000.0 * t).sin()) as f32);
        }
        let bars = analyzer.levels();
        assert!(bars[12] > 0.88 && bars[28] > 0.6 && bars[20] == 0.0);
        assert!((bars[12] - bars[28] - 20.0 / 72.0).abs() < 0.025);
        analyzer.reset();
        analyzer.add(f32::NAN);
        analyzer.add(f32::INFINITY);
        assert_eq!(analyzer.levels(), [0.0; 40]);
    }
}
