//! Spectrum of the selected multimedia render endpoint. Only the worker
//! owns WASAPI objects; the UI reads a timestamped copy of the last spectrum.
use crate::spectrum::Spectrum;
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, RecvTimeoutError, Sender},
};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::E_INVALIDARG,
    Media::{
        Audio::{
            AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE,
            IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, IMMEndpoint,
            MMDeviceEnumerator, WAVE_FORMAT_PCM, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eRender,
        },
        KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE},
        Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT},
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize,
    },
};
use windows::core::{Interface, PCWSTR, Result};

const STALE: Duration = Duration::from_millis(250);
const DEVICE_CHECK: Duration = Duration::from_secs(1);
type Bars = [f32; 40];
type Latest = Mutex<Option<(Instant, Bars)>>;

pub struct Meter {
    target: String,
    cancel: Option<Sender<()>>,
    tx: Sender<Request>,
    latest: Arc<Latest>,
}

struct Request {
    id: Vec<u16>,
    cancel: Receiver<()>,
    latest: Arc<Latest>,
}

impl Meter {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<Request>();
        let _ = thread::Builder::new()
            .name("Playback spectrum".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok() {
                    while let Ok(request) = rx.recv() {
                        monitor(&request, &wake);
                    }
                    unsafe { CoUninitialize() };
                }
            });
        Self {
            target: String::new(),
            cancel: None,
            tx,
            latest: Arc::default(),
        }
    }

    pub fn follow(&mut self, id: &str) {
        if self.target == id {
            return;
        }
        self.cancel = None;
        self.target = id.to_owned();
        // Separate snapshots so the last packet of the previous device can
        // never repopulate the new device's FFT, even during a rapid A-B-A.
        self.latest = Arc::default();
        if !id.is_empty() {
            let (tx, cancel) = mpsc::channel();
            self.cancel = Some(tx);
            let _ = self.tx.send(Request {
                id: id.encode_utf16().chain([0]).collect(),
                cancel,
                latest: self.latest.clone(),
            });
        }
    }

    pub fn levels(&self) -> Bars {
        if self.cancel.is_some()
            && let Some((time, bars)) = *self.latest.lock().unwrap()
            && time.elapsed() < STALE
        {
            return bars;
        }
        [0.0; 40]
    }
}

// Exclusive playback can temporarily block loopback. Keep probing the same
// endpoint at a low rate; a different default device bypasses the cooldown.
#[derive(Default)]
struct Retry {
    id: Vec<u16>,
    failures: u8,
    retry_at: Option<Instant>,
}

impl Retry {
    fn can_open(&mut self, id: &[u16], now: Instant) -> bool {
        if self.id != id {
            self.id = id.to_vec();
            self.stable();
        }
        self.retry_at.is_none_or(|time| now >= time)
    }

    fn failure(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        let delay = match self.failures {
            1 => 2500,
            2 => 8000,
            _ => 30_000,
        };
        self.retry_at = Some(now + Duration::from_millis(delay));
    }

    fn stable(&mut self) {
        self.failures = 0;
        self.retry_at = None;
    }
}

fn endpoint(devices: &IMMDeviceEnumerator, id: &[u16]) -> Result<IMMDevice> {
    // Only render IDs from the active endpoint list may reach loopback.
    unsafe {
        let device = devices.GetDevice(PCWSTR(id.as_ptr()))?;
        if device.GetState()? != DEVICE_STATE_ACTIVE
            || device.cast::<IMMEndpoint>()?.GetDataFlow()? != eRender
        {
            return Err(E_INVALIDARG.into());
        }
        Ok(device)
    }
}

fn monitor(request: &Request, wake: &dyn Fn()) {
    let rx = &request.cancel;
    let latest = &request.latest;
    let mut retry = Retry::default();
    while matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        let devices = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
        if let Ok(devices) = devices
            && let Ok(device) = endpoint(&devices, &request.id)
            && retry.can_open(&request.id, Instant::now())
        {
            let result = capture(&device, rx, latest, &mut retry, wake);
            *latest.lock().unwrap() = None;
            match result {
                Ok(End::Disabled) => return,
                Ok(End::DeviceChanged) => continue,
                Err(_) => retry.failure(Instant::now()),
            }
        }
        let delay = retry
            .retry_at
            .and_then(|t| t.checked_duration_since(Instant::now()))
            .unwrap_or(DEVICE_CHECK)
            .min(DEVICE_CHECK);
        if rx.recv_timeout(delay) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

enum End {
    Disabled,
    DeviceChanged,
}

fn capture(
    device: &IMMDevice,
    rx: &Receiver<()>,
    latest: &Latest,
    retry: &mut Retry,
    wake: &dyn Fn(),
) -> Result<End> {
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let format = unsafe {
        // WASAPI owns the format layout; the caller frees this copy even if
        // validation or shared-mode initialization fails.
        let raw = client.GetMixFormat()?;
        let result = Format::parse(raw).and_then(|format| {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                1_000_000, // 100 ms of buffering in 100 ns units
                0,
                raw,
                None,
            )?;
            Ok(format)
        });
        CoTaskMemFree(Some(raw.cast()));
        result?
    };
    let stream: IAudioCaptureClient = unsafe { client.GetService()? };
    let mut fft = Spectrum::new(format.rate);
    unsafe { client.Start()? };
    let start = Instant::now();
    let mut check = start;
    let mut last_signal = None;
    let result = loop {
        if rx.recv_timeout(Duration::from_millis(20)) != Err(RecvTimeoutError::Timeout) {
            break Ok(End::Disabled);
        }
        let now = Instant::now();
        if now.duration_since(check) >= DEVICE_CHECK {
            check = now;
            if !matches!(unsafe { device.GetState() }, Ok(DEVICE_STATE_ACTIVE)) {
                break Ok(End::DeviceChanged);
            }
            if now.duration_since(start) >= Duration::from_secs(60) {
                retry.stable();
            }
        }
        // An idle engine may stop issuing packets entirely. Forget the old
        // FFT window before processing any packets that follow a gap.
        if last_signal.is_some_and(|time| now.duration_since(time) >= STALE) {
            fft.reset();
            last_signal = None;
            *latest.lock().unwrap() = None;
        }
        match format.drain(&stream, &mut fft) {
            Ok(Some(true)) => {
                let resumed = last_signal.is_none();
                last_signal = Some(now);
                let bars = fft.levels();
                *latest.lock().unwrap() = Some((now, bars));
                // Wake the idle UI on the first packet. During playback the
                // analyzer keeps its own clock, independent of WASAPI buffers.
                if resumed {
                    wake();
                }
            }
            Ok(Some(false)) => {
                last_signal = None;
                *latest.lock().unwrap() = None;
            }
            Ok(None) => {}
            Err(error) => break Err(error),
        }
    };
    let _ = unsafe { client.Stop() };
    result
}

struct Format {
    rate: u32,
    stride: usize,
    width: usize,
    float: bool,
}

impl Format {
    // `raw` points to a complete GetMixFormat allocation including cbSize bytes.
    unsafe fn parse(raw: *const WAVEFORMATEX) -> Result<Self> {
        let base = unsafe { *raw };
        let tag = match u32::from(base.wFormatTag) {
            WAVE_FORMAT_EXTENSIBLE
                if usize::from(base.cbSize)
                    >= size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>() =>
            {
                let subtype = unsafe { (*raw.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat };
                if subtype == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                    WAVE_FORMAT_IEEE_FLOAT
                } else if subtype == KSDATAFORMAT_SUBTYPE_PCM {
                    WAVE_FORMAT_PCM
                } else {
                    return Err(E_INVALIDARG.into());
                }
            }
            tag => tag,
        };
        let rate = base.nSamplesPerSec;
        let width = usize::from(base.wBitsPerSample) / 8;
        let stride = usize::from(base.nBlockAlign);
        if !matches!(
            (tag, base.wBitsPerSample),
            (WAVE_FORMAT_IEEE_FLOAT, 32) | (WAVE_FORMAT_PCM, 16 | 24 | 32)
        ) || !(8000..=768000).contains(&rate)
            || base.nChannels == 0
            || width * usize::from(base.nChannels) != stride
        {
            return Err(E_INVALIDARG.into());
        }
        Ok(Self {
            rate,
            stride,
            width,
            float: tag == WAVE_FORMAT_IEEE_FLOAT,
        })
    }

    fn mono(&self, frame: &[u8]) -> f32 {
        let mut sum = 0.0;
        for bytes in frame.chunks_exact(self.width) {
            sum += match self.width {
                2 => f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.0,
                3 => i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) as f32 / 2147483648.0,
                _ if self.float => {
                    let x = f32::from_le_bytes(bytes.try_into().unwrap());
                    if x.is_finite() { x } else { 0.0 }
                }
                _ => i32::from_le_bytes(bytes.try_into().unwrap()) as f32 / 2147483648.0,
            };
        }
        sum / (self.stride / self.width) as f32
    }

    // None = no packets. Some(false) = explicit silence, including zero PCM.
    fn drain(&self, stream: &IAudioCaptureClient, fft: &mut Spectrum) -> Result<Option<bool>> {
        let mut signal = None;
        // Bound work per wake-up in case an endpoint produces data continuously.
        for _ in 0..32 {
            if unsafe { stream.GetNextPacketSize()? } == 0 {
                break;
            }
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            unsafe { stream.GetBuffer(&mut data, &mut frames, &mut flags, None, None)? };
            if frames == 0 {
                break;
            }
            if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                fft.reset();
            }
            let mut audible = false;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !data.is_null() {
                // The packet has exactly `frames` complete interleaved frames,
                // and its pointer is valid only up to ReleaseBuffer.
                let len = frames as usize * self.stride;
                let packet = unsafe { std::slice::from_raw_parts(data, len) };
                for frame in packet.chunks_exact(self.stride) {
                    let sample = self.mono(frame);
                    audible |= sample != 0.0;
                    fft.add(sample);
                }
            }
            unsafe { stream.ReleaseBuffer(frames)? };
            if !audible && signal != Some(false) {
                fft.reset();
            }
            signal = Some(audible);
        }
        Ok(signal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_or_disabled_output_is_silent() {
        let (tx, rx) = mpsc::channel();
        let mut meter = Meter {
            target: String::new(),
            cancel: None,
            tx,
            latest: Arc::default(),
        };
        meter.follow("USB");
        let old = rx.recv().unwrap();
        *meter.latest.lock().unwrap() = Some((Instant::now() - STALE, [1.0; 40]));
        assert_eq!(meter.levels(), [0.0; 40]);
        *meter.latest.lock().unwrap() = Some((Instant::now(), [0.3; 40]));
        assert_eq!(meter.levels(), [0.3; 40]);
        meter.follow("Speakers");
        assert!(matches!(
            old.cancel.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
        *old.latest.lock().unwrap() = Some((Instant::now(), [1.0; 40]));
        assert_eq!(meter.levels(), [0.0; 40]);
        meter.follow("");
        assert_eq!(meter.levels(), [0.0; 40]);
        meter.follow("USB");
        assert_eq!(meter.levels(), [0.0; 40]);
    }

    #[test]
    fn retries_follow_device_identity() {
        let mut retry = Retry::default();
        let t = Instant::now();
        assert!(retry.can_open(&[1], t));
        retry.failure(t);
        assert!(!retry.can_open(&[1], t + Duration::from_millis(2499)));
        let t = t + Duration::from_millis(2500);
        assert!(retry.can_open(&[1], t));
        retry.failure(t);
        assert!(!retry.can_open(&[1], t + Duration::from_secs(7)));
        let t = t + Duration::from_secs(8);
        assert!(retry.can_open(&[1], t));
        retry.failure(t);
        assert!(!retry.can_open(&[1], t + Duration::from_secs(29)));
        let t = t + Duration::from_secs(30);
        assert!(retry.can_open(&[1], t));
        retry.failure(t);
        assert!(retry.can_open(&[2], t));
        retry.failure(t);
        retry.stable();
        assert!(retry.can_open(&[2], t));
    }

    #[test]
    fn retries_survive_a_long_exclusive_session() {
        let mut retry = Retry::default();
        let mut t = Instant::now();
        for _ in 0..300 {
            assert!(retry.can_open(&[1], t));
            retry.failure(t);
            assert!(!retry.can_open(&[1], t));
            t += Duration::from_secs(30);
        }
        assert!(retry.can_open(&[1], t));
        retry.stable();
        retry.failure(t);
        assert!(retry.can_open(&[1], t + Duration::from_millis(2500)));
    }

    #[test]
    fn validate_layout_and_downmix_signed_samples() {
        let mut fmt = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                cbSize: 22,
                nBlockAlign: 6,
                nChannels: 2,
                nSamplesPerSec: 48000,
                wBitsPerSample: 24,
                ..Default::default()
            },
            SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
            ..Default::default()
        };
        let parse =
            |f: &WAVEFORMATEXTENSIBLE| unsafe { Format::parse(std::ptr::from_ref(f).cast()) };
        let parsed = parse(&fmt).unwrap();
        assert_eq!(parsed.mono(&[0, 0, 128, 0, 0, 64]), -0.25);
        fmt.SubFormat = KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
        assert!(parse(&fmt).is_err());
        fmt.Format.wBitsPerSample = 32;
        assert!(parse(&fmt).is_err());
        fmt.Format.nBlockAlign = 8;
        let float = parse(&fmt).unwrap();
        let frame = [0.5_f32.to_le_bytes(), f32::NAN.to_le_bytes()].concat();
        assert_eq!(float.mono(&frame), 0.25);
        fmt.Format.cbSize = 0;
        assert!(parse(&fmt).is_err());
    }
}
