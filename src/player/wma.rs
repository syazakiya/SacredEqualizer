//! Synchronous Media Foundation reader, confined to the local decoding worker.
use super::Pcm;
use std::path::Path;
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::*},
    core::{GUID, HSTRING, Result},
};

const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const TICKS: f64 = 10_000_000.0;

struct Runtime;

impl Runtime {
    fn start() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                CoUninitialize();
                return Err(e);
            }
        }
        Ok(Self)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub(super) struct Reader {
    source: IMFSourceReader,
    rate: u32,
    channels: usize,
    samples: Vec<f32>,
    next: usize,
    seek_to: Option<i64>,
    eof: bool,
    // Fields drop in declaration order. Release the reader before MF and COM.
    _runtime: Runtime,
}

impl Reader {
    pub(super) fn open(path: &Path) -> std::result::Result<(Self, u32, f64), String> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let (decoder, ticks) = Self::create(&path).map_err(|e| e.to_string())?;
        let rate = decoder.rate;
        if !(1..=2).contains(&decoder.channels) || !(8000..=192000).contains(&rate) {
            return Err("Нужен моно- или стереофайл с частотой от 8 до 192 кГц.".into());
        }
        if ticks == 0 || ticks > i64::MAX as u64 {
            return Err("Не удалось прочитать длительность записи.".into());
        }
        Ok((decoder, rate, ticks as f64 / TICKS))
    }

    fn create(path: &Path) -> Result<(Self, u64)> {
        let runtime = Runtime::start()?;
        unsafe {
            // Open a filesystem byte stream; never pass a user-supplied URL to a resolver.
            let file = MFCreateFile(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                &HSTRING::from(path.as_os_str()),
            )?;
            let source = MFCreateSourceReaderFromByteStream(&file, None)?;
            source.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            source.SetStreamSelection(AUDIO, true)?;
            let ty = MFCreateMediaType()?;
            ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            ty.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            source.SetCurrentMediaType(AUDIO, None, &ty)?;
            let format = source.GetCurrentMediaType(AUDIO)?;
            let rate = format.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
            let channels = format.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
            let duration = source
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
            let ticks = u64::try_from(&duration)?;
            Ok((
                Self {
                    source,
                    rate,
                    channels,
                    samples: Vec::new(),
                    next: 0,
                    seek_to: None,
                    eof: false,
                    _runtime: runtime,
                },
                ticks,
            ))
        }
    }

    fn refill(&mut self) -> Result<()> {
        let (mut flags, mut time, mut sample) = (0, 0, None);
        unsafe {
            self.source.ReadSample(
                AUDIO,
                0,
                None,
                Some(&mut flags),
                Some(&mut time),
                Some(&mut sample),
            )?;
            if flags
                & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0) as u32
                != 0
            {
                return Err(MF_E_INVALID_STREAM_DATA.into());
            }
            self.eof = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            let Some(sample) = sample else { return Ok(()) };
            let buffer = sample.ConvertToContiguousBuffer()?;
            let bytes = buffer.GetCurrentLength()? as usize;
            if bytes == 0 {
                return Ok(());
            }
            if !bytes.is_multiple_of(4 * self.channels) {
                return Err(MF_E_INVALID_STREAM_DATA.into());
            }
            self.samples.resize(bytes / 4, 0.0);
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            // Copy just this sample, with no alignment requirement on the MF buffer.
            std::ptr::copy_nonoverlapping(data, self.samples.as_mut_ptr().cast(), bytes);
            buffer.Unlock()?;
        }
        // SetCurrentPosition can land earlier than requested, at an ASF packet boundary.
        self.next = 0;
        if let Some(target) = self.seek_to {
            let frames =
                (target.saturating_sub(time) as f64 * self.rate as f64 / TICKS).round() as usize;
            self.next = frames.min(self.samples.len() / self.channels) * self.channels;
            if self.next < self.samples.len() {
                self.seek_to = None;
            }
        }
        Ok(())
    }
}

impl Pcm for Reader {
    fn frame(&mut self) -> std::result::Result<Option<[f32; 2]>, String> {
        while self.next == self.samples.len() {
            if self.eof {
                return Ok(None);
            }
            self.refill().map_err(|e| e.to_string())?;
        }
        let left = self.samples[self.next];
        self.next += self.channels;
        Ok(Some([left, self.samples[self.next - 1]]))
    }

    fn seek(&mut self, seconds: f64) -> std::result::Result<(), String> {
        let ticks = (seconds * TICKS).round() as i64;
        unsafe {
            self.source
                .SetCurrentPosition(&GUID::zeroed(), &ticks.into())
        }
        .map_err(|e| e.to_string())?;
        self.seek_to = Some(ticks);
        self.samples.clear();
        self.next = 0;
        self.eof = false;
        Ok(())
    }
}
