//! Local playlist. After probing the file, decoding, EQ and FFT run on a producer thread.
//! The output callback consumes a small, bounded queue of ready stereo frames.

use crate::{
    limiter::Limiter,
    mix::{HZ, Mix},
    spectrum::Spectrum,
};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source, mixer::Mixer};
use std::f64::consts::{SQRT_2, TAU};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{
    Arc, Mutex, OnceLock,
    mpsc::{self, Receiver, Sender, SyncSender},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

mod wma;

// Normalized biquad, transposed direct form II. Coefficients are shared by
// left and right, but the delay lines must stay independent.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z1: [f64; 2],
    z2: [f64; 2],
}

impl Biquad {
    fn normalized(b: [f64; 3], [a0, a1, a2]: [f64; 3]) -> Self {
        Self {
            b: b.map(|v| v / a0),
            a: [a1 / a0, a2 / a0],
            ..Self::default()
        }
    }

    fn peak(rate: u32, hz: i32, q: f64, db: f64) -> Self {
        let gain = 10_f64.powf(db / 40.0);
        let (sin, cos) = (TAU * hz as f64 / rate as f64).sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            [1.0 + alpha * gain, -2.0 * cos, 1.0 - alpha * gain],
            [1.0 + alpha / gain, -2.0 * cos, 1.0 - alpha / gain],
        )
    }

    fn low_shelf(rate: u32, hz: i32, db: f64) -> Self {
        let gain = 10_f64.powf(db / 40.0);
        let (sin, cos) = (TAU * hz as f64 / rate as f64).sin_cos();
        let beta = SQRT_2 * gain.sqrt() * sin; // shelf slope = 1
        let (plus, minus) = (gain + 1.0, gain - 1.0);
        Self::normalized(
            [
                gain * (plus - minus * cos + beta),
                2.0 * gain * (minus - plus * cos),
                gain * (plus - minus * cos - beta),
            ],
            [
                plus + minus * cos + beta,
                -2.0 * (minus + plus * cos),
                plus + minus * cos - beta,
            ],
        )
    }

    fn process(&mut self, frame: &mut [f64; 2]) {
        for (ch, sample) in frame.iter_mut().enumerate() {
            let y = self.b[0] * *sample + self.z1[ch];
            self.z1[ch] = self.b[1] * *sample - self.a[0] * y + self.z2[ch];
            self.z2[ch] = self.b[2] * *sample - self.a[1] * y;
            *sample = y;
        }
    }
}

struct Bank {
    mix: Mix,
    filters: [Biquad; 12],
    count: usize,
    gain: f64,
    limiter: Limiter,
}

impl Bank {
    fn new(mix: Mix, rate: u32) -> Self {
        let gain = 10_f64.powf((mix.master.min(0) - mix.reserve()) as f64 / 20.0);
        let mut bank = Self {
            mix,
            filters: [Biquad::default(); 12],
            count: 0,
            gain,
            limiter: Limiter::new(mix.master.clamp(0, 48) as f64 / 48.0),
        };
        if !mix.enabled {
            return bank;
        }
        let mut add = |filter| {
            bank.filters[bank.count] = filter;
            bank.count += 1;
        };
        if mix.bass > 0 {
            // Ease off as the manual fader goes from +4 to +12 dB.
            let boost = |manual: i32| {
                let overlap = ((manual as f64 - 4.0) / 8.0).clamp(0.0, 1.0);
                mix.bass as f64 - mix.bass.min(8) as f64 * overlap
            };
            let shelf = 0.32 * boost(mix.bands[0]);
            let kick = boost(mix.bands[1]);
            if shelf > 0.0 {
                add(Biquad::low_shelf(rate, 130, shelf));
            }
            if kick > shelf {
                add(Biquad::peak(rate, 73, 0.72, kick - shelf));
            }
        }
        for (hz, db) in HZ.into_iter().zip(mix.bands) {
            if db != 0 && (hz as f64) < rate as f64 * 0.49 {
                add(Biquad::peak(rate, hz, 1.41, db as f64));
            }
        }
        bank
    }

    fn process(&mut self, frame: [f64; 2]) -> [f64; 2] {
        if !self.mix.enabled {
            let peak = frame[0].abs().max(frame[1].abs()).max(1.0);
            return frame.map(|s| s / peak);
        }
        let mut filtered = frame.map(|s| s * self.gain);
        for filter in &mut self.filters[..self.count] {
            filter.process(&mut filtered);
        }
        self.limiter.process(filtered)
    }
}

struct Processor {
    rate: u32,
    current: Bank,
    previous: Option<Bank>,
    remaining: u32,
}

/// Prepare filters on the control thread and crossfade in the cable callback.
pub struct CableDsp(Processor);

impl CableDsp {
    pub fn new(rate: u32, mix: Mix) -> Self {
        Self(Processor::new(rate, mix))
    }

    pub fn ready(&self) -> bool {
        self.0.previous.is_none()
    }

    pub fn transition(&mut self, next: Self) {
        self.0.transition(next.0.current);
    }

    pub fn process(&mut self, stereo: &mut [f32; 2]) {
        if self.0.current.mix.enabled || self.0.previous.is_some() {
            *stereo = self.0.frame(*stereo);
        }
    }
}

impl Processor {
    fn new(rate: u32, mix: Mix) -> Self {
        Self {
            rate,
            current: Bank::new(mix, rate),
            previous: None,
            remaining: 0,
        }
    }

    fn apply(&mut self, mix: Mix) {
        if self.previous.is_none() && mix != self.current.mix {
            self.transition(Bank::new(mix, self.rate));
        }
    }

    fn transition(&mut self, next: Bank) {
        if self.current.mix == next.mix {
            return;
        }
        self.previous = Some(std::mem::replace(&mut self.current, next));
        self.remaining = self.rate / 50; // 20 ms filter crossfade
    }

    fn frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        // Keep invalid floating-point files out of the recursive filters.
        let frame = input.map(|s| {
            if s.is_finite() {
                s.clamp(-8.0, 8.0) as f64
            } else {
                0.0
            }
        });
        let mut out = self.current.process(frame);
        if let Some(previous) = &mut self.previous {
            let old = previous.process(frame);
            let weight = self.remaining as f64 / (self.rate / 50) as f64;
            for ch in 0..2 {
                out[ch] += (old[ch] - out[ch]) * weight;
            }
            self.remaining -= 1;
            if self.remaining == 0 {
                self.previous = None;
            }
        }
        out.map(|s| s as f32)
    }
}

type FileDecoder = Decoder<BufReader<File>>;

enum Input {
    Rodio(FileDecoder, f64),
    Wma(PathBuf),
}

trait Pcm {
    fn frame(&mut self) -> Result<Option<[f32; 2]>, String>;
    fn seek(&mut self, seconds: f64) -> Result<(), String>;
}

impl Pcm for FileDecoder {
    fn frame(&mut self) -> Result<Option<[f32; 2]>, String> {
        let Some(left) = self.next() else {
            return Ok(None);
        };
        let right = if self.channels().get() == 2 {
            self.next().unwrap_or(0.0)
        } else {
            left
        };
        Ok(Some([left, right]))
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        self.try_seek(Duration::try_from_secs_f64(seconds).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }
}

fn decode(path: &Path) -> Result<(FileDecoder, f64), String> {
    let file = File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "Аудиофайл не найден.".to_owned(),
        _ => e.to_string(),
    })?;
    // Decoder::try_from(File) supplies the byte length for MP3/AAC seeking.
    let decoder = Decoder::try_from(file).map_err(|e| e.to_string())?;
    if !(1..=2).contains(&decoder.channels().get())
        || !(8000..=192000).contains(&decoder.sample_rate().get())
    {
        return Err("Нужен моно- или стереофайл с частотой от 8 до 192 кГц.".into());
    }
    let duration = decoder
        .total_duration()
        .filter(|d| !d.is_zero())
        .ok_or("Не удалось прочитать длительность записи.")?;
    Ok((decoder, duration.as_secs_f64()))
}

enum Command {
    Mix(Mix),
    Seek { seconds: f64, generation: u64 },
}

const FRAMES: usize = 512;

struct Block {
    generation: u64,
    position: f64,
    levels: [f32; 40],
    frames: [[f32; 2]; FRAMES],
    len: usize,
}

impl Block {
    fn empty() -> Self {
        Self {
            generation: 0,
            position: 0.0,
            levels: [0.0; 40],
            frames: [[0.0; 2]; FRAMES],
            len: 0,
        }
    }
}

fn produce(
    mut decoder: impl Pcm,
    rate: u32,
    duration: f64,
    mut mix: Mix,
    commands: Receiver<Command>,
    blocks: SyncSender<Block>,
) -> Result<(), String> {
    let mut processor = Processor::new(rate, mix);
    let mut spectrum = Spectrum::new(rate);
    let mut until_fft = 0;
    let mut levels = [0.0; 40];
    let mut generation = 0;
    let mut position = 0.0;
    let mut ended = false;
    loop {
        // After EOF the source stays available for seek/replay, with the
        // producer asleep until the next command. Coalesce scrub requests.
        let first = if ended {
            let Ok(command) = commands.recv() else {
                return Ok(());
            };
            Some(command)
        } else {
            None
        };
        let mut seek = None;
        for command in first.into_iter().chain(commands.try_iter()) {
            match command {
                Command::Mix(m) => mix = m,
                Command::Seek {
                    seconds,
                    generation: id,
                } => seek = Some((seconds, id)),
            }
        }
        if let Some((seconds, id)) = seek {
            // An exact seek to duration is outside the packet table in some
            // containers. Publish the same end marker as a natural EOF.
            if duration == seconds {
                ended = true;
                if blocks
                    .send(Block {
                        generation: id,
                        ..Block::empty()
                    })
                    .is_err()
                {
                    return Ok(());
                }
                continue;
            }
            decoder.seek(seconds)?;
            position = seconds;
            generation = id;
            ended = false;
            processor = Processor::new(rate, mix);
            spectrum.reset();
            until_fft = 0;
        }
        if ended {
            continue;
        }
        processor.apply(mix);
        let mut block = Block {
            generation,
            position,
            ..Block::empty()
        };
        let limit = FRAMES.min((rate / 80) as usize);
        for frame in &mut block.frames[..limit] {
            let Some(input) = decoder.frame()? else { break };
            *frame = processor.frame(input);
            spectrum.add((frame[0] + frame[1]) * 0.5);
            block.len += 1;
        }
        ended = block.len == 0;
        position += block.len as f64 / rate as f64;
        if until_fft <= block.len && !ended {
            levels = spectrum.levels();
            // Carry the partial block forward so the visualizer averages 40 Hz.
            until_fft += rate as usize / 40;
        }
        until_fft -= block.len;
        block.levels = levels;
        if blocks.send(block).is_err() {
            return Ok(());
        }
    }
}

struct Progress {
    position: f64,
    levels: [f32; 40],
}

struct Transport {
    duration: OnceLock<f64>,
    paused: AtomicBool,
    stopped: AtomicBool,
    generation: AtomicU64,
    ended: AtomicU64,
    progress: Mutex<Progress>,
}

impl Transport {
    fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire) == self.generation.load(Ordering::Acquire)
    }
}

struct Playback {
    rate: u32,
    transport: Arc<Transport>,
    blocks: Receiver<Block>,
    current: Block,
    next: usize,
    right: Option<f32>,
}

impl Playback {
    fn frame(&mut self) -> [f32; 2] {
        if self.transport.paused.load(Ordering::Relaxed) || self.transport.ended() {
            return [0.0; 2];
        }
        while self.current.generation != self.transport.generation.load(Ordering::Acquire)
            || self.next == self.current.len
        {
            let Ok(block) = self.blocks.try_recv() else {
                return [0.0; 2];
            };
            if block.generation != self.transport.generation.load(Ordering::Acquire) {
                continue; // seek superseded this batch
            }
            if block.len == 0 {
                self.transport
                    .ended
                    .store(block.generation, Ordering::Release);
                return [0.0; 2];
            }
            if let Ok(mut progress) = self.transport.progress.try_lock()
                && block.generation == self.transport.generation.load(Ordering::Acquire)
            {
                progress.position = block.position;
                progress.levels = block.levels;
            }
            self.current = block;
            self.next = 0;
        }
        let frame = self.current.frames[self.next];
        self.next += 1;
        frame
    }
}

impl Iterator for Playback {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        if self.transport.stopped.load(Ordering::Relaxed) {
            return None;
        }
        let [left, right] = self.frame();
        self.right = Some(right);
        Some(left)
    }
}

impl Source for Playback {
    fn channels(&self) -> rodio::ChannelCount {
        rodio::ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        rodio::SampleRate::new(self.rate).unwrap()
    }
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct Track {
    transport: Arc<Transport>,
    commands: Sender<Command>,
    worker: JoinHandle<Result<(), String>>,
}

impl Track {
    fn start(input: Input, mix: Mix, mixer: &Mixer, position: f64) -> Result<Self, String> {
        let transport = Arc::new(Transport {
            duration: OnceLock::new(),
            paused: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            ended: AtomicU64::new(u64::MAX),
            progress: Mutex::new(Progress {
                position,
                levels: [0.0; 40],
            }),
        });
        let (commands, requests) = mpsc::channel();
        // Request the seek before attaching a new decoder. Even a very fast
        // callback cannot emit the start of the track on reconnection.
        if position > 0.0 {
            commands
                .send(Command::Seek {
                    seconds: position,
                    generation: 0,
                })
                .map_err(|e| e.to_string())?;
        }
        let (sender, blocks) = mpsc::sync_channel(3);
        let state = transport.clone();
        let mixer = mixer.clone();
        let attach = move |rate, duration| {
            let _ = state.duration.set(duration);
            mixer.add(Playback {
                rate,
                transport: state,
                blocks,
                current: Block::empty(),
                next: 0,
                right: None,
            });
        };
        // Keep rodio's synchronous metadata. Media Foundation must be opened,
        // used and released on the same COM worker, without waiting in the UI.
        let builder = thread::Builder::new().name("local audio".into());
        let worker = match input {
            Input::Rodio(decoder, duration) => {
                let rate = decoder.sample_rate().get();
                attach(rate, duration);
                builder.spawn(move || produce(decoder, rate, duration, mix, requests, sender))
            }
            Input::Wma(path) => builder.spawn(move || {
                let (decoder, rate, duration) = wma::Reader::open(&path)?;
                attach(rate, duration);
                produce(decoder, rate, duration, mix, requests, sender)
            }),
        }
        .map_err(|e| e.to_string())?;
        Ok(Self {
            transport,
            commands,
            worker,
        })
    }
}

#[derive(Clone, Copy)]
struct Bookmark {
    position: f64,
    duration: f64,
}

#[derive(Default)]
pub struct Player {
    files: Vec<PathBuf>,
    index: usize,
    mix: Mix,
    track: Option<Track>,
    mixer: Option<Mixer>,
    stream: Option<MixerDeviceSink>,
    target: String,
    parked: Option<Bookmark>,
    output: Option<cpal::Device>,
    cable_input: Option<cpal::Device>,
    output_failed: Arc<AtomicBool>,
}

impl Player {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn waiting(&self) -> bool {
        self.parked.is_some()
    }

    pub fn output_failed(&self) -> bool {
        self.output_failed.load(Ordering::Acquire)
    }

    /// Drop the old renderer and its entire queue before any new route can
    /// start. Preserve the playlist, including a paused or disconnected item.
    pub fn route_to(&mut self, id: &str, invalidated: bool) {
        if !invalidated && self.target.eq_ignore_ascii_case(id) {
            return;
        }
        if let Some(track) = &self.track {
            track.transport.paused.store(true, Ordering::Release);
            self.parked = Some(Bookmark {
                position: self.position(),
                duration: self.duration(),
            });
        }
        self.release_output();
        self.target = id.to_owned();
        self.mix.master = 0;
    }

    fn local_mix(&self) -> Mix {
        if self.feeds_cable() {
            Mix {
                enabled: false,
                ..Mix::default()
            }
        } else {
            self.mix
        }
    }
    pub fn feeds_cable(&self) -> bool {
        self.output
            .as_ref()
            .zip(self.cable_input.as_ref())
            .is_some_and(|(a, b)| crate::cable::same(a, b))
    }
    pub fn set_mix(&mut self, mix: Mix, cable_input: Option<&cpal::Device>) {
        let before = self.local_mix();
        self.cable_input = cable_input.cloned();
        self.mix = mix;
        let mix = self.local_mix();
        if mix != before
            && let Some(track) = &self.track
        {
            let _ = track.commands.send(Command::Mix(mix));
            // Do not resume with buffered samples from a louder setting.
            if track.transport.paused.load(Ordering::Relaxed) {
                let _ = self.seek(self.position());
            }
        }
    }

    pub fn open(&mut self, files: Vec<PathBuf>) -> Result<(), String> {
        if files.is_empty() {
            return Err("Выберите музыкальные файлы, например MP3, FLAC или WAV.".into());
        }
        self.files = files;
        self.load(0)
    }

    fn load(&mut self, index: usize) -> Result<(), String> {
        self.stop();
        self.parked = None;
        self.index = index;
        if let Err(error) = self.start(index, 0.0) {
            if !self.waiting() {
                self.close();
            }
            return Err(error);
        }
        Ok(())
    }

    fn start(&mut self, index: usize, position: f64) -> Result<(), String> {
        let path = &self.files[index];
        let input = if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wma"))
        {
            Input::Wma(path.clone())
        } else {
            let (decoder, duration) = decode(path)?;
            Input::Rodio(decoder, duration)
        };
        if self.mixer.is_none() {
            self.parked.get_or_insert(Bookmark {
                position,
                duration: match &input {
                    Input::Rodio(_, duration) => *duration,
                    Input::Wma(_) => 0.0,
                },
            });
            use cpal::traits::HostTrait;
            // Always request a specific render endpoint, even in Auto mode.
            // The OS default stream can reroute before we have reset Master.
            if self.target.is_empty() {
                return Err("Нет устройства вывода.".into());
            }
            let id = cpal::DeviceId::new(cpal::HostId::Wasapi, &self.target);
            let device = cpal::default_host()
                .device_by_id(&id)
                .ok_or("Нет устройства вывода.")?;
            self.output_failed = Arc::default();
            let failed = self.output_failed.clone();
            let mut stream = DeviceSinkBuilder::from_device(device.clone())
                .and_then(|builder| {
                    builder
                        .with_error_callback(move |e| {
                            if crate::output::invalidates_stream(&e) {
                                failed.store(true, Ordering::Release);
                            }
                        })
                        .open_sink_or_fallback()
                })
                .map_err(|e| e.to_string())?;
            stream.log_on_drop(false);
            self.mixer = Some(stream.mixer().clone());
            self.stream = Some(stream);
            self.output = Some(device);
        }
        self.track = Some(Track::start(
            input,
            self.local_mix(),
            self.mixer.as_ref().unwrap(),
            position,
        )?);
        self.parked = None;
        Ok(())
    }

    pub fn loaded(&self) -> bool {
        self.track.is_some() || self.waiting()
    }

    pub fn title(&self) -> String {
        if !self.loaded() {
            return String::new();
        }
        let name = self.files[self.index]
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        if self.files.len() == 1 {
            name.into_owned()
        } else {
            format!("{}/{}    {name}", self.index + 1, self.files.len())
        }
    }

    pub fn playing(&self) -> bool {
        self.track
            .as_ref()
            .is_some_and(|t| !t.transport.paused.load(Ordering::Relaxed) && !t.transport.ended())
    }

    pub fn position(&self) -> f64 {
        if let Some(saved) = self.parked {
            return saved.position;
        }
        self.track.as_ref().map_or(0.0, |t| {
            t.transport
                .progress
                .lock()
                .unwrap()
                .position
                .min(self.duration())
        })
    }

    pub fn duration(&self) -> f64 {
        if let Some(saved) = self.parked {
            return saved.duration;
        }
        self.track
            .as_ref()
            .and_then(|t| t.transport.duration.get())
            .copied()
            .unwrap_or(0.0)
    }

    pub fn toggle(&mut self) -> Result<(), String> {
        if let Some(saved) = self.parked {
            return self.start(self.index, saved.position);
        }
        if let Some(track) = &self.track {
            if track.transport.ended() {
                track.transport.paused.store(false, Ordering::Relaxed);
                self.seek(0.0)?;
            } else {
                track.transport.paused.fetch_xor(true, Ordering::Relaxed);
            }
        }
        Ok(())
    }

    pub fn skip(&mut self, delta: i32) -> Result<(), String> {
        if !self.files.is_empty() {
            let next = (self.index as i64 + delta as i64).rem_euclid(self.files.len() as i64);
            self.load(next as usize)?;
        }
        Ok(())
    }

    pub fn seek(&mut self, seconds: f64) -> Result<(), String> {
        if let Some(saved) = &mut self.parked {
            saved.position = seconds.max(0.).min(saved.duration);
            return Ok(());
        }
        if let Some(track) = &self.track {
            let seconds = seconds.max(0.0).min(self.duration());
            let mut progress = track.transport.progress.lock().unwrap();
            let generation = track.transport.generation.fetch_add(1, Ordering::AcqRel) + 1;
            progress.position = seconds;
            progress.levels.fill(0.0);
            track
                .commands
                .send(Command::Seek {
                    seconds,
                    generation,
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(track) = self.track.take() {
            track.transport.stopped.store(true, Ordering::Release);
        }
    }

    pub fn close(&mut self) {
        self.files.clear();
        self.parked = None;
        self.release_output();
    }

    fn release_output(&mut self) {
        self.stop();
        self.mixer = None;
        self.stream = None;
        self.output = None;
        self.output_failed = Arc::default();
    }

    pub fn tick(&mut self) -> Result<(), String> {
        if let Some(track) = &self.track {
            if track.worker.is_finished() {
                let track = self.track.take().unwrap();
                track.transport.stopped.store(true, Ordering::Release);
                self.close();
                return track
                    .worker
                    .join()
                    .unwrap_or_else(|_| Err("Не удалось открыть трек".into()));
            }
            if track.transport.ended() {
                if self.index + 1 < self.files.len() {
                    return self.load(self.index + 1);
                }
                track.transport.paused.store(true, Ordering::Relaxed);
                self.seek(0.0)?;
            }
        }
        Ok(())
    }

    pub fn levels(&self) -> [f32; 40] {
        if self.playing() {
            self.track
                .as_ref()
                .unwrap()
                .transport
                .progress
                .lock()
                .unwrap()
                .levels
        } else {
            [0.0; 40]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;

    fn offline_mixer(rate: u32) -> (Mixer, rodio::mixer::MixerSource) {
        rodio::mixer::mixer(
            rodio::ChannelCount::new(2).unwrap(),
            rodio::SampleRate::new(rate).unwrap(),
        )
    }

    fn gain_db(mix: Mix, hz: f64) -> f64 {
        let mut processor = Processor::new(RATE, mix);
        let mut energy = 0.0;
        for i in 0..RATE / 2 {
            let sample = 0.1 * (TAU * hz * i as f64 / RATE as f64).sin() as f32;
            let [left, right] = processor.frame([sample, 0.0]);
            assert_eq!(right, 0.0);
            if i >= RATE / 4 {
                energy += (left as f64).powi(2);
            }
        }
        10.0 * (energy / (RATE / 4) as f64 / 0.005).log10()
    }

    #[test]
    fn bass_eq_and_auto_headroom() {
        let bass = Mix {
            bass: 12,
            auto: false,
            ..Mix::default()
        };
        assert!((gain_db(bass, 72.0) - 12.0).abs() < 0.5);
        assert!(gain_db(bass, 100.0) > 8.0);
        assert!(gain_db(bass, 32.0) > 4.0);
        assert!(gain_db(bass, 2000.0).abs() < 0.1);
        let mut band = Mix {
            auto: false,
            ..Mix::default()
        };
        band.bands[5] = 6;
        assert!((gain_db(band, 1000.0) - 6.0).abs() < 0.1);
        band.auto = true;
        assert!((gain_db(band, 1000.0) + 1.0).abs() < 0.1);
        let high = Mix {
            bands: [12; 10],
            auto: false,
            ..Mix::default()
        };
        assert_eq!(Bank::new(high, 8000).count, 7);
    }

    #[test]
    fn bass_cut_never_builds_gain_after_a_pause_or_seek() {
        let high = Mix {
            bass: 24,
            ..Mix::default()
        };
        let mut file = Processor::new(RATE, high);
        let mut cable = CableDsp::new(RATE, high);
        let last = file.current.gain;
        for bass in [10, 0] {
            let next = file.current.mix.protect_cut(Mix { bass, ..high }, false);
            file.apply(next);
            cable.transition(CableDsp::new(RATE, next));
            assert_eq!(file.current.gain, last);
            for _ in 0..RATE / 10 {
                let mut frame = [0.1, -0.1];
                let expected = file.frame(frame);
                cable.process(&mut frame);
                assert_eq!(frame, expected);
                assert_eq!(file.current.gain, last);
            }
        }
        assert!(last < 1.);
        for _ in 0..RATE {
            file.frame([0.; 2]);
        }
        assert_eq!(file.current.gain, last);
        let mut fresh = Processor::new(RATE, file.current.mix);
        assert_eq!(file.frame([0.2; 2]), fresh.frame([0.2; 2]));
    }

    #[test]
    fn gain_crossfade_and_bypass() {
        let mut p = Processor::new(RATE, Mix::default());
        let mut last = p.frame([0.3; 2])[0];
        p.apply(Mix {
            master: -12,
            ..Mix::default()
        });
        for _ in 0..=RATE / 50 {
            let next = p.frame([0.3; 2])[0];
            assert!(next <= last && last - next < 0.001);
            last = next;
        }
        assert!((last - 0.3 * 10_f32.powf(-0.6)).abs() < 0.0001);
        let dry = Mix {
            enabled: false,
            master: 48,
            bass: 24,
            ..Mix::default()
        };
        p.apply(dry);
        for _ in 0..RATE / 50 {
            p.frame([0.1, -0.3]);
        }
        assert_eq!(p.frame([0.1, -0.3]), [0.1, -0.3]);
        assert_eq!(p.frame([2.0, -0.5]), [1.0, -0.25]);
    }

    #[test]
    fn cable_matches_local_and_bypasses_dry() {
        let mix = Mix {
            master: 48,
            bass: 6,
            ..Mix::default()
        };
        let mut cable = CableDsp::new(RATE, mix);
        let mut local = Processor::new(RATE, mix);
        for sample in [f32::MAX, f32::NAN, f32::INFINITY, 0.1, -0.5, 1.0] {
            let mut frame = [sample, -sample * 0.25];
            let expected = local.frame(frame);
            cable.process(&mut frame);
            assert_eq!(frame, expected);
            assert!(frame.iter().all(|v| v.abs() <= 0.630001));
        }
        let mut dry = CableDsp::new(
            RATE,
            Mix {
                enabled: false,
                ..mix
            },
        );
        let mut frame = [1.2, -0.2];
        dry.process(&mut frame);
        assert_eq!(frame, [1.2, -0.2]);
    }

    fn write_wav(path: &Path, rate: u32) {
        let frames = rate / 4;
        let len = 2 * frames;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + len).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(rate.to_le_bytes());
        wav.extend((2 * rate).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend(len.to_le_bytes());
        for i in 0..frames {
            let sample = if i < frames / 2 { 4096_i16 } else { -4096_i16 };
            wav.extend(sample.to_le_bytes());
        }
        std::fs::write(path, wav).unwrap();
    }

    #[test]
    fn change_or_disconnect_parks_playlist_until_play_and_drops_buffered_boost() {
        let temp = tempfile::tempdir().unwrap();
        let track = temp.path().join("two.wav");
        write_wav(&track, RATE);
        for paused in [true, false] {
            let (first, mut old) = offline_mixer(RATE);
            let mut p = Player {
                target: "USB".into(),
                mixer: Some(first),
                mix: Mix {
                    master: 48,
                    ..Mix::default()
                },
                ..Player::new()
            };
            p.open(vec![track.clone(), track.clone()]).unwrap();
            p.skip(1).unwrap();
            if paused {
                p.toggle().unwrap();
            }
            p.seek(0.17).unwrap();
            p.route_to("usb", false);
            assert_eq!(p.playing(), !paused);
            let stale_callback = p.output_failed.clone();
            p.route_to("", true);
            assert!(p.loaded() && p.waiting() && !p.playing());
            assert_eq!(p.title(), "2/2    two");
            assert_eq!(p.position(), 0.17);
            assert_eq!(p.duration(), 0.25);
            assert_eq!(p.mix.master, 0);
            assert!(p.toggle().is_err()); // missing device never opens a fallback
            assert!(old.by_ref().take(512).all(|s| s == 0.));
            p.seek(0.18).unwrap();
            p.route_to("Speakers", false);
            p.route_to("USB", false);
            stale_callback.store(true, Ordering::Release);
            assert!(!p.output_failed());
            assert_eq!(p.position(), 0.18);
            assert_eq!(p.levels(), [0.; 40]);
            let (second, mut new_output) = offline_mixer(44100);
            p.mixer = Some(second);
            p.tick().unwrap();
            assert!(!p.playing());
            p.toggle().unwrap();
            assert!(p.playing() && !p.waiting());
            let start = std::time::Instant::now();
            loop {
                let sample = new_output.next().unwrap();
                if sample != 0. {
                    // The file begins with positive samples; the saved section
                    // is negative. Neither the intro nor boosted PCM may leak.
                    assert!((-0.125..0.).contains(&sample), "{sample}");
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::yield_now();
            }
            p.close();
            assert!(!p.waiting() && !p.loaded());
        }
    }

    #[test]
    fn offline_playlist_seek_pause_and_natural_end() {
        let temp = tempfile::tempdir().unwrap();
        let a = temp.path().join("a.wav");
        let b = temp.path().join("b.wav");
        write_wav(&a, RATE);
        write_wav(&b, RATE);
        let (mixer, mut output) = offline_mixer(RATE);
        let mut player = Player {
            mixer: Some(mixer),
            ..Player::new()
        };
        player.open(vec![a, b]).unwrap();
        assert!(player.playing());
        assert_eq!(player.title(), "1/2    a");
        assert_eq!(player.duration(), 0.25);
        player.skip(-1).unwrap();
        assert_eq!(player.title(), "2/2    b");
        player.skip(1).unwrap();
        player.toggle().unwrap();
        player.seek(0.16).unwrap();
        assert_eq!(player.position(), 0.16);
        assert!(!player.playing());
        assert_eq!(player.levels(), [0.0; 40]);
        assert!(output.by_ref().take(256).all(|s| s == 0.0));
        player.toggle().unwrap();
        // Drain the offline mixer, allowing for silent underruns while the
        // worker decodes. No output device is opened by this test.
        let mut drain = |player: &Player| {
            let start = std::time::Instant::now();
            let mut first_sample = None;
            while player.playing() {
                for _ in 0..512 {
                    let left = output.next().unwrap();
                    assert_eq!(Some(left), output.next());
                    if left != 0.0 {
                        first_sample.get_or_insert(left);
                    }
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::yield_now();
            }
            first_sample.unwrap()
        };
        assert_eq!(drain(&player), -0.125);
        player.tick().unwrap();
        assert_eq!(player.title(), "2/2    b");
        assert_eq!(drain(&player), 0.125);
        player.tick().unwrap();
        assert!(player.loaded() && !player.playing());
        assert_eq!(player.position(), 0.0);
        player.toggle().unwrap();
        assert_eq!(drain(&player), 0.125);
        player.tick().unwrap();
        player.seek(f64::INFINITY).unwrap();
        assert_eq!(player.position(), player.duration());
        player.toggle().unwrap();
        let start = std::time::Instant::now();
        while player.playing() {
            assert!(output.by_ref().take(256).all(|s| s == 0.0));
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
        player.tick().unwrap();
        assert_eq!(player.position(), 0.0);
        player.close();
        assert!(!player.loaded());
    }

    #[test]
    fn wma_open_errors_are_reported_by_the_worker() {
        let temp = tempfile::tempdir().unwrap();
        let (mixer, _output) = offline_mixer(RATE);
        let mut player = Player {
            mixer: Some(mixer),
            ..Player::new()
        };
        player.open(vec![temp.path().join("missing.WMA")]).unwrap();
        let start = std::time::Instant::now();
        while player.tick().is_ok() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
        assert!(!player.loaded());
    }

    #[test]
    fn reject_unsupported_rates_before_opening_output() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("invalid.wav");
        write_wav(&path, 4000);
        assert!(decode(&path).is_err());
    }
}
