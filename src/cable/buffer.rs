//! Asynchronous stereo rate conversion between two independent WASAPI clocks.
use crossbeam_queue::ArrayQueue;
use std::{f64::consts::PI, sync::Arc};

const TAPS: usize = 128;
const PHASES: usize = 128;
type Frame = [f32; 2];

// Build the fractional-delay filters once, outside the callbacks. Leave a
// transition band below the lower Nyquist frequency when changing rates.
fn filters(ratio: f64) -> Vec<[f32; TAPS]> {
    let cutoff = if ratio == 1.0 {
        1.0
    } else {
        0.95 / ratio.max(1.0)
    };
    (0..=PHASES)
        .map(|p| {
            let mut taps = std::array::from_fn(|i| {
                let x = i as f64 - (TAPS / 2 - 1) as f64 - p as f64 / PHASES as f64;
                let angle = 2.0 * PI * x / TAPS as f64;
                let blackman = 0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos();
                let sinc = if x == 0.0 {
                    cutoff
                } else {
                    (PI * cutoff * x).sin() / (PI * x)
                };
                (sinc * blackman) as f32
            });
            let sum: f32 = taps.iter().sum();
            taps.iter_mut().for_each(|tap| *tap /= sum);
            taps
        })
        .collect()
}

pub(super) struct Buffered {
    pub(super) data: Arc<ArrayQueue<Frame>>,
    input_rate: f64,
    ratio: f64,
    step: f64,
    block_frames: usize,
    target: usize,
    primed: bool,
    phase: f64,
    filters: Vec<[f32; TAPS]>,
    // Mirror writes so the convolution always sees a contiguous window.
    history: [Frame; TAPS * 2],
    head: usize,
}

impl Buffered {
    pub(super) fn new(input_rate: u32, output_rate: u32) -> Self {
        let ratio = input_rate as f64 / output_rate as f64;
        Self {
            data: Arc::new(ArrayQueue::new(input_rate as usize / 5)),
            input_rate: input_rate as f64,
            ratio,
            step: ratio,
            block_frames: 0,
            target: input_rate as usize * 30 / 1000,
            primed: false,
            phase: 1.0,
            filters: filters(ratio),
            history: [[0.; 2]; TAPS * 2],
            head: 0,
        }
    }

    pub(super) fn begin_block(&mut self) {
        let block = std::mem::take(&mut self.block_frames) as f64 * self.ratio;
        // Reserve a full render callback plus scheduling slack even on
        // devices that use longer periods than the usual 10 ms.
        self.target = self
            .target
            .max((block + 0.015 * self.input_rate).ceil() as usize)
            .min(self.data.capacity() * 3 / 4);
        let queued = self.data.len();
        if !self.primed {
            self.primed = queued >= self.target;
            self.step = self.ratio;
            return;
        }
        // 1 ms of persistent excess calls for 50 ppm faster consumption.
        // Smooth over two seconds so packet arrival jitter barely affects pitch.
        let error = (queued as f64 - self.target as f64) / self.input_rate;
        let desired = self.ratio * (1.0 + (error / 20.0).clamp(-0.002, 0.002));
        self.step += (desired - self.step) * block / (2.0 * self.input_rate + block);
    }

    pub(super) fn frame(&mut self) -> Frame {
        self.block_frames += 1;
        if !self.primed {
            return [0.; 2];
        }
        while self.phase >= 1.0 {
            let Some(frame) = self.data.pop() else {
                self.primed = false;
                self.phase = 1.0;
                self.history.fill([0.; 2]);
                return [0.; 2];
            };
            self.history[self.head] = frame;
            self.history[self.head + TAPS] = frame;
            self.head = (self.head + 1) % TAPS;
            self.phase -= 1.0;
        }
        let pos = self.phase * PHASES as f64;
        self.phase += self.step;
        // At unity the integer-phase filter is just the delayed input.
        if self.ratio == 1.0 && pos == 0.0 {
            return self.history[self.head + TAPS / 2 - 1];
        }
        let i = pos as usize;
        let frac = (pos - i as f64) as f32;
        let (a, b) = (&self.filters[i], &self.filters[i + 1]);
        let window = &self.history[self.head..self.head + TAPS];
        let mut out = [0.; 2];
        for j in 0..TAPS {
            let w = a[j] + frac * (b[j] - a[j]);
            out[0] += w * window[j][0];
            out[1] += w * window[j][1];
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underrun_is_silent_and_rebuffers_without_old_audio() {
        let mut b = Buffered::new(48000, 48000);
        for _ in 0..b.target - 1 {
            b.data.push([0.5, -0.5]).unwrap();
        }
        b.begin_block();
        assert_eq!(b.frame(), [0.; 2]);
        b.data.push([0.5, -0.5]).unwrap();
        for _ in 0..3 {
            b.begin_block();
            for _ in 0..480 {
                b.frame();
            }
        }
        assert!(b.primed);
        // The low-water correction can stretch this burst by one frame.
        b.frame();
        assert_eq!(b.frame(), [0.; 2]);
        assert!(!b.primed);
        for _ in 0..b.target {
            b.data.push([0.; 2]).unwrap();
        }
        b.begin_block();
        assert!(b.primed);
        for _ in 0..TAPS {
            assert_eq!(b.frame(), [0.; 2]);
        }
    }

    #[test]
    fn stereo_pitch_and_alias_rejection() {
        for (input, output) in [(44100, 48000), (48000, 44100), (96000, 44100)] {
            let mut b = Buffered::new(input, output);
            let tone = |hz: f64, t: f64| (2.0 * PI * hz * t).sin() as f32;
            for i in 0..input / 10 {
                let t = i as f64 / input as f64;
                b.data.push([tone(16000., t), tone(23000., t)]).unwrap();
            }
            b.begin_block();
            for i in 0..output / 12 {
                let [left, right] = b.frame();
                if i < 2 * TAPS as u32 {
                    continue;
                }
                let t = i as f64 / output as f64 - (TAPS / 2) as f64 / input as f64;
                assert!((left - tone(16000., t)).abs() < 0.001);
                if input > output {
                    assert!(right.abs() < 0.002);
                }
            }
        }
    }

    #[test]
    fn independent_clocks_keep_a_bounded_reserve() {
        // Scale the sample rates down for a fast two-minute simulation.
        // Deliver 10 ms capture packets in bursts against 8 ms render blocks.
        for ppm in [-500_i64, 500] {
            let mut b = Buffered::new(1000, 1250);
            let mut sent = 0;
            for block in 0..15000 {
                let arrived = 30 + block * 8 * (1_000_000 + ppm) / 1_000_000;
                while sent + 10 <= arrived {
                    for _ in 0..10 {
                        b.data.push([0.5; 2]).unwrap();
                    }
                    sent += 10;
                }
                b.begin_block();
                for _ in 0..10 {
                    b.frame();
                }
                assert!(b.primed);
                assert!((4..=40).contains(&b.data.len()));
            }
            assert!((b.step / b.ratio - 1.0 - ppm as f64 * 1e-6).abs() < 0.00005);
        }
    }
}
