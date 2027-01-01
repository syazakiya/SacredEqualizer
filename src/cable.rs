//! Listen to the virtual *render* endpoint with WASAPI loopback. This also
//! works with a disabled recording endpoint and never opens a microphone.
mod buffer;
use crate::{mix::Mix, player::CableDsp, spectrum::Spectrum};
use buffer::Buffered;
use cpal::{
    Device, SampleFormat, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

pub fn vb_cable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("vb-audio") && n.contains("cable")
}
fn is_cable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    vb_cable(name) || n.ends_with("(virtual audio cable)")
}
pub fn same(a: &Device, b: &Device) -> bool {
    matches!((a.as_inner(),b.as_inner()),(cpal::platform::DeviceInner::Wasapi(x),cpal::platform::DeviceInner::Wasapi(y)) if x==y)
}
fn err(e: impl ToString) -> String {
    e.to_string()
}

pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub device: Device,
}
#[derive(Default)]
pub struct Devices {
    pub inputs: Vec<Endpoint>,
    pub outputs: Vec<Endpoint>,
}
impl Devices {
    pub fn scan() -> Result<Self, String> {
        let host = cpal::default_host();
        let (mut inputs, mut outputs): (Vec<_>, Vec<_>) = crate::routing::render_list()
            .map_err(err)?
            .into_iter()
            .filter_map(|(id, name)| {
                let device = host.device_by_id(&cpal::DeviceId::new(cpal::HostId::Wasapi, &id))?;
                Some(Endpoint { id, name, device })
            })
            .partition(|d| is_cable(&d.name));
        inputs.sort_by_key(|d| !vb_cable(&d.name));
        if let Ok((default, _)) = crate::routing::default_render() {
            outputs.sort_by_key(|d| d.id != default);
        }
        Ok(Self { inputs, outputs })
    }
}

pub struct Cable {
    _streams: [Stream; 2],
    rate: u32,
    pending: Arc<ArrayQueue<CableDsp>>,
    samples: Arc<ArrayQueue<f32>>,
    spectrum: Spectrum,
    failed: Arc<AtomicBool>,
    signal: Arc<AtomicU32>,
    pub source: Device,
    pub source_id: String,
    permitted: Arc<AtomicBool>,
}
impl Cable {
    pub fn start(input: &Endpoint, output: &Endpoint, mix: Mix) -> Result<Self, String> {
        if !is_cable(&input.name) || is_cable(&output.name) || same(&input.device, &output.device) {
            return Err("Проверьте выбранные устройства.".into());
        }
        let src = &input.device;
        let dest = &output.device;
        let a = src.default_output_config().map_err(err)?;
        let b = dest.default_output_config().map_err(err)?;
        let rate = b.sample_rate();
        if [&a, &b].iter().any(|c| {
            !(44100..=96000).contains(&c.sample_rate())
                || c.channels() != 2
                || c.sample_format() != SampleFormat::F32
        }) {
            return Err("В свойствах обоих устройств Windows выберите стерео, 48 000 Гц.".into());
        }
        let failed = Arc::new(AtomicBool::new(false));
        let fail = |flag: Arc<AtomicBool>| {
            move |e: cpal::Error| {
                if crate::output::invalidates_stream(&e) {
                    flag.store(true, Ordering::Release);
                }
            }
        };
        let mut buffer = Buffered::new(a.sample_rate(), rate);
        // Start silent. No samples from before the routing transaction may
        // enter a selected-app mix. Revocation is final for this stream.
        let permitted = Arc::new(AtomicBool::new(false));
        let receiving = permitted.clone();
        let sending = permitted.clone();
        let queue = buffer.data.clone();
        let capture = src
            .build_input_stream(
                a.config(),
                move |data: &[f32], _| {
                    if !receiving.load(Ordering::Acquire) {
                        return;
                    }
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
        let signal = Arc::new(AtomicU32::new(0));
        let live = signal.clone();
        let render = dest
            .build_output_stream(
                b.config(),
                move |data: &mut [f32], _| {
                    if !sending.load(Ordering::Acquire) {
                        data.fill(0.);
                        return;
                    }
                    buffer.begin_block();
                    let mut audible = false;
                    if dsp.ready()
                        && let Some(new) = update.pop()
                    {
                        dsp.transition(new);
                    }
                    for pair in data.as_chunks_mut::<2>().0 {
                        let mut frame = buffer.frame();
                        audible |= frame[0].abs().max(frame[1].abs()) > 0.00001;
                        dsp.process(&mut frame);
                        pair.copy_from_slice(&frame);
                        viz.force_push((frame[0] + frame[1]) * 0.5);
                    }
                    let ttl = if audible {
                        rate / 2
                    } else {
                        live.load(Ordering::Relaxed)
                            .saturating_sub((data.len() / 2) as u32)
                    };
                    live.store(ttl, Ordering::Relaxed);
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
            signal,
            source: src.clone(),
            source_id: input.id.clone(),
            permitted,
            rate,
            spectrum: Spectrum::new(rate),
        })
    }
    pub fn permit(&self) {
        self.permitted.store(true, Ordering::Release);
    }
    pub fn silence(&self) {
        self.permitted.store(false, Ordering::Release);
    }
    pub fn take_failure(&self) -> bool {
        self.failed.swap(false, Ordering::AcqRel)
    }
    pub fn signal(&self) -> bool {
        self.signal.load(Ordering::Relaxed) > 0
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
        assert!(is_cable("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(is_cable("Line 1 (Virtual Audio Cable)"));
        assert!(!is_cable("Microphone (Realtek Audio)"));
        assert!(!is_cable("USB Cable"));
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
