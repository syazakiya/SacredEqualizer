//! VB-CABLE is a separate, user-installed Windows endpoint. Never switch the
//! Windows default device, capture an arbitrary microphone, or feed a cable back into itself.
use crate::{mix::Mix, player::CableDsp, spectrum::Spectrum};
use cpal::{
    Device, SampleFormat, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn is_cable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("vb-audio") && n.contains("cable")
}
fn err(e: impl ToString) -> String {
    e.to_string()
}

#[derive(Default)]
pub struct Devices {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
}
impl Devices {
    pub fn scan() -> Result<Self, String> {
        let host = cpal::default_host();
        let names = |device: Device| device.name().ok();
        let inputs = host
            .input_devices()
            .map_err(err)?
            .filter_map(names)
            .filter(|n| is_cable(n))
            .collect();
        let mut outputs: Vec<_> = host
            .output_devices()
            .map_err(err)?
            .filter_map(names)
            .filter(|n| !is_cable(n))
            .collect();
        if let Some(default) = host.default_output_device().and_then(|d| d.name().ok()) {
            outputs.sort_by_key(|name| name != &default);
        }
        Ok(Self { inputs, outputs })
    }
}

struct Buffered {
    data: Arc<ArrayQueue<[f32; 2]>>,
    primed: bool,
    target: usize,
}
impl Buffered {
    fn new(rate: u32) -> Self {
        let target = rate as usize / 40;
        Self {
            data: Arc::new(ArrayQueue::new(target * 4)),
            primed: false,
            target,
        }
    }
    fn frame(&mut self) -> [f32; 2] {
        if !self.primed {
            if self.data.len() < self.target {
                return [0.; 2];
            }
            self.primed = true;
        }
        self.data.pop().unwrap_or_else(|| {
            self.primed = false;
            [0.; 2]
        })
    }
}
pub struct Cable {
    _streams: [Stream; 2],
    rate: u32,
    pending: Arc<ArrayQueue<CableDsp>>,
    samples: Arc<ArrayQueue<f32>>,
    spectrum: Spectrum,
    failed: Arc<AtomicBool>,
}
impl Cable {
    pub fn start(input: &str, output: &str, mix: Mix) -> Result<Self, String> {
        if !is_cable(input) || is_cable(output) {
            return Err("VB-CABLE: invalid route".into());
        }
        let host = cpal::default_host();
        let src = host
            .input_devices()
            .map_err(err)?
            .find(|d| d.name().as_deref().ok() == Some(input))
            .ok_or(input)?;
        let dest = host
            .output_devices()
            .map_err(err)?
            .find(|d| d.name().as_deref().ok() == Some(output))
            .ok_or(output)?;
        let a = src.default_input_config().map_err(err)?;
        let b = dest.default_output_config().map_err(err)?;
        let rate = a.sample_rate().0;
        if rate != b.sample_rate().0
            || !(44100..=96000).contains(&rate)
            || [&a, &b]
                .iter()
                .any(|c| c.channels() != 2 || c.sample_format() != SampleFormat::F32)
        {
            return Err(
                "VB-CABLE: set both endpoints to stereo, 48 000 Hz in Windows → Sound → Advanced."
                    .into(),
            );
        }
        let failed = Arc::new(AtomicBool::new(false));
        let fail =
            |flag: Arc<AtomicBool>| move |_: cpal::StreamError| flag.store(true, Ordering::Release);
        let mut buffer = Buffered::new(rate);
        let queue = buffer.data.clone();
        let capture = src
            .build_input_stream(
                &a.config(),
                move |data: &[f32], _| {
                    for pair in data.as_chunks::<2>().0 {
                        queue.force_push(*pair);
                    }
                },
                fail(failed.clone()),
                None,
            )
            .map_err(err)?;
        let mut dsp = CableDsp::new(rate, mix);
        let pending = Arc::new(ArrayQueue::new(1));
        let update = pending.clone();
        let samples = Arc::new(ArrayQueue::new(rate as usize / 8));
        let viz = samples.clone();
        let render = dest
            .build_output_stream(
                &b.config(),
                move |data: &mut [f32], _| {
                    if dsp.ready()
                        && let Some(new) = update.pop()
                    {
                        dsp.transition(new);
                    }
                    for pair in data.as_chunks_mut::<2>().0 {
                        let mut frame = buffer.frame();
                        dsp.process(&mut frame);
                        pair.copy_from_slice(&frame);
                        viz.force_push((frame[0] + frame[1]) * 0.5);
                    }
                },
                fail(failed.clone()),
                None,
            )
            .map_err(err)?;
        capture.play().map_err(err)?;
        render.play().map_err(err)?;
        Ok(Self {
            _streams: [capture, render],
            pending,
            samples,
            failed,
            rate,
            spectrum: Spectrum::new(rate),
        })
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
    pub fn apply(&self, mix: Mix) {
        self.pending.force_push(CableDsp::new(self.rate, mix));
    }
    pub fn levels(&mut self) -> [f32; 40] {
        for _ in 0..self.samples.len() {
            if let Some(x) = self.samples.pop() {
                self.spectrum.add(x);
            }
        }
        self.spectrum.levels()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cable_only() {
        assert!(is_cable("CABLE Output (VB-Audio Virtual Cable)"));
        assert!(!is_cable("Microphone (Realtek Audio)"));
        assert!(!is_cable("USB Cable"));
    }
    #[test]
    fn underrun_is_silent_and_rebuffers() {
        let mut b = Buffered::new(80);
        b.data.force_push([0.5, -0.5]);
        assert_eq!(b.frame(), [0.; 2]);
        b.data.force_push([0.2; 2]);
        assert_eq!(b.frame(), [0.5, -0.5]);
        assert_eq!(b.frame(), [0.2; 2]);
        assert_eq!(b.frame(), [0.; 2]);
        assert!(!b.primed);
    }

    #[test]
    fn changes_blend_into_dry_output() {
        let mut dsp = CableDsp::new(48000, Mix::default().tone(1));
        dsp.transition(CableDsp::new(
            48000,
            Mix {
                enabled: false,
                ..Mix::default()
            },
        ));
        assert!(!dsp.ready());
        for _ in 0..960 {
            dsp.process(&mut [0.2; 2]);
        }
        assert!(dsp.ready());
        let mut sample = [0.1, 0.4];
        dsp.process(&mut sample);
        assert_eq!(sample, [0.1, 0.4]);
    }
}
