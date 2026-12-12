//! Voice call with the people who are connected.
//! - Their microphone plays on this computer's speakers (`Player`), if "Voice call" is allowed here.
//! - This computer's microphone is sent to them only after "Talk" is pressed in its window. It is
//!   always off at the start, goes off when the last one leaves, and no message can turn it on.
//!
//! Both directions: 16 kHz mono, IMA ADPCM like the shared sound (about 9 KB/s while speaking,
//! nothing in the pauses), in binary messages, big-endian:
//! `[3] [1] [samples u16] [rate u32] [value i16] [index u8] [0]`, then two samples per byte
//! (the first in the low 4 bits). Mirrored in web/app.js.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};

use crate::agent::Shared;
use crate::audio::Adpcm;

/// Windows only for now; viewers show no microphone button elsewhere.
pub const SUPPORTED: bool = cfg!(windows);

const RATE: u32 = 16_000;
/// Samples in a packet: 20 ms.
const PACKET: usize = 320;
const HEADER: usize = 12;
/// Quieter than this (RMS) is a pause; keep sending for this many packets after the last word.
const QUIET: f32 = 60.0;
const HANG_PACKETS: u32 = 25;

// --------------------------------------------------------------- packets ---
#[derive(Default)]
struct Encoder {
    state: Adpcm,
    pending: Vec<i16>,
    quiet: u32,
}

impl Encoder {
    fn push(&mut self, pcm: &[i16], mut send: impl FnMut(Vec<u8>)) {
        self.pending.extend_from_slice(pcm);
        let pending = std::mem::take(&mut self.pending);
        let mut packets = pending.chunks_exact(PACKET);
        for p in &mut packets {
            let rms = (p.iter().map(|s| (*s as f32).powi(2)).sum::<f32>() / PACKET as f32).sqrt();
            self.quiet = if rms < QUIET { self.quiet.saturating_add(1) } else { 0 };
            if self.quiet <= HANG_PACKETS {
                send(self.packet(p));
            }
        }
        self.pending = packets.remainder().to_vec();
    }

    fn packet(&mut self, pcm: &[i16]) -> Vec<u8> {
        let mut b = Vec::with_capacity(HEADER + PACKET / 2);
        b.extend([3, 1]);
        b.extend((PACKET as u16).to_be_bytes());
        b.extend(RATE.to_be_bytes());
        b.extend((self.state.value as i16).to_be_bytes());
        b.extend([self.state.index as u8, 0]);
        for s in pcm.chunks_exact(2) {
            let (a, c) = (self.state.encode(s[0]), self.state.encode(s[1]));
            b.push(a | c << 4);
        }
        b
    }
}

/// None for anything that is not a voice packet (it comes from the network).
pub fn decode(b: &[u8]) -> Option<Vec<i16>> {
    if b.len() != HEADER + PACKET / 2 || b[..2] != [3, 1] {
        return None;
    }
    if b[2..4] != (PACKET as u16).to_be_bytes() || b[4..8] != RATE.to_be_bytes() || b[10] > 88 {
        return None;
    }
    let mut st = Adpcm { value: i16::from_be_bytes([b[8], b[9]]) as i32, index: b[10] as i32 };
    Some(b[HEADER..].iter().flat_map(|c| [c & 15, c >> 4]).map(|c| st.decode(c)).collect())
}

// ------------------------------------------------- their voice, played here ---
static PLAYERS: AtomicUsize = AtomicUsize::new(0);

/// Somebody's voice may be playing here: the shared sound must leave it out, or they hear themselves.
pub fn playing() -> bool {
    PLAYERS.load(Ordering::Relaxed) > 0
}

/// Plays one viewer's voice until it is dropped.
pub struct Player {
    tx: SyncSender<Vec<i16>>,
}

impl Player {
    pub fn start() -> Player {
        let (tx, rx) = sync_channel::<Vec<i16>>(50);
        PLAYERS.fetch_add(1, Ordering::Relaxed);
        std::thread::spawn(move || {
            while let Err(e) = system::play(&rx) {
                warn!("voice: cannot play: {e}");
                std::thread::sleep(Duration::from_secs(1));
                // what came meanwhile is old now; stop if nobody is sending any more
                let end = loop {
                    if let Err(e) = rx.try_recv() {
                        break e;
                    }
                };
                if end == TryRecvError::Disconnected {
                    break;
                }
            }
            PLAYERS.fetch_sub(1, Ordering::Relaxed);
        });
        Player { tx }
    }

    pub fn push(&self, pcm: Vec<i16>) {
        let _ = self.tx.try_send(pcm); // full: the speakers are stuck, drop it
    }
}

/// Why a voice would not be heard here, if so.
pub fn speakers_silent() -> Option<&'static str> {
    system::speakers_silent()
}

// ------------------------------------------ this computer's microphone, sent ---
type Listeners = Arc<Mutex<Vec<(u64, mpsc::Sender<Message>)>>>;

pub struct Voice {
    ui: Shared,
    listeners: Listeners,
    /// Set while the microphone is on; `true` inside stops it.
    mic: Mutex<Option<Arc<AtomicBool>>>,
}

impl Voice {
    pub fn new(ui: Shared) -> Arc<Voice> {
        Arc::new(Voice { ui, listeners: Arc::default(), mic: Mutex::new(None) })
    }

    pub fn join(&self, id: u64, out: mpsc::Sender<Message>) {
        self.listeners.lock().unwrap().push((id, out));
    }

    pub fn leave(&self, id: u64) {
        let nobody = {
            let mut l = self.listeners.lock().unwrap();
            l.retain(|x| x.0 != id);
            l.is_empty()
        };
        if nobody {
            self.set_mic(false);
        }
    }

    pub fn mic_on(&self) -> bool {
        self.mic.lock().unwrap().is_some()
    }

    /// Only the window calls this with `true`.
    pub fn set_mic(&self, on: bool) {
        let mut mic = self.mic.lock().unwrap();
        if on == mic.is_some() || (on && self.listeners.lock().unwrap().is_empty()) {
            return;
        }
        if let Some(stop) = mic.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.ui.lock().unwrap().mic_error = None;
        if !on {
            info!("voice: microphone off");
            return;
        }
        info!("voice: microphone on");
        let stop = Arc::new(AtomicBool::new(false));
        *mic = Some(stop.clone());
        let (ui, listeners) = (self.ui.clone(), self.listeners.clone());
        std::thread::spawn(move || send_mic(&stop, &ui, &listeners));
    }
}

fn send_mic(stop: &AtomicBool, ui: &Shared, listeners: &Listeners) {
    let mut enc = Encoder::default();
    let mut checked: Option<Instant> = None;
    loop {
        let r = system::record(stop, &mut |pcm| {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            // it records silence without saying why
            if checked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                checked = Some(Instant::now());
                ui.lock().unwrap().mic_error = system::mic_muted().then(|| "it is muted in Windows".to_string());
            }
            enc.push(pcm, |p| {
                for (_, out) in listeners.lock().unwrap().iter() {
                    // connection too slow: drop it instead of getting later and later
                    let _ = out.try_send(Message::Binary(p.clone().into()));
                }
            });
        });
        // (a newer recording may have its own error by now, so leave `mic_error` alone)
        if stop.load(Ordering::Relaxed) {
            return;
        }
        // Ok = another microphone or other speakers were chosen: record again
        if let Err(e) = r {
            warn!("voice: microphone: {e}");
            ui.lock().unwrap().mic_error = Some(e);
            checked = None;
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

// --------------------------------------------------------------- Windows ---
#[cfg(windows)]
mod system {
    use super::*;
    use std::cell::UnsafeCell;
    use std::collections::VecDeque;
    use std::mem::ManuallyDrop;
    use std::sync::mpsc::RecvTimeoutError;
    use windows::core::{implement, Interface, Result as WinResult, GUID};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::Media::DxMediaObjects::*;
    use windows::Win32::Media::MediaFoundation::{CWMAudioAEC, FORMAT_WaveFormatEx, MEDIASUBTYPE_PCM, MEDIATYPE_Audio};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };

    fn with_com<T>(f: impl FnOnce() -> WinResult<T>) -> WinResult<T> {
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = f();
            if com.is_ok() {
                CoUninitialize();
            }
            r
        }
    }

    unsafe fn default_device(flow: EDataFlow) -> WinResult<(IMMDevice, String)> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let d = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
            let p = d.GetId()?;
            let id = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            Ok((d, id))
        }
    }

    pub fn speakers_silent() -> Option<&'static str> {
        with_com(|| unsafe {
            let v: IAudioEndpointVolume = default_device(eRender)?.0.Activate(CLSCTX_ALL, None)?;
            Ok(if v.GetMute()?.as_bool() {
                Some("muted")
            } else if v.GetMasterVolumeLevelScalar()? < 0.01 {
                Some("turned down to 0")
            } else {
                None
            })
        })
        .unwrap_or(Some("not available"))
    }

    pub fn mic_muted() -> bool {
        with_com(|| unsafe {
            let v: IAudioEndpointVolume = default_device(eCapture)?.0.Activate(CLSCTX_ALL, None)?;
            Ok(v.GetMute()?.as_bool())
        })
        .unwrap_or(false)
    }

    /// 16 kHz mono on a device; Windows converts.
    unsafe fn open(device: &IMMDevice) -> WinResult<IAudioClient> {
        unsafe {
            let c: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000 /* 200 ms */, 0, &FORMAT, None)?;
            Ok(c)
        }
    }

    /// Ok = nobody is sending any more.
    pub fn play(rx: &Receiver<Vec<i16>>) -> Result<(), String> {
        /// Gathered before playing, so small delays are not heard.
        const START: usize = RATE as usize * 80 / 1000;
        /// More than this waiting is too late: catch up.
        const MOST: usize = RATE as usize * 400 / 1000;
        with_com(|| unsafe {
            let mut queue: VecDeque<i16> = VecDeque::new();
            let mut since = Instant::now(); // when the first waiting sample came
            'device: loop {
                let (device, id) = default_device(eRender)?;
                let client = open(&device)?;
                let out: IAudioRenderClient = client.GetService()?;
                let room = client.GetBufferSize()?.min(RATE * 60 / 1000);
                client.Start()?;
                let mut playing = false;
                let mut checked = Instant::now();
                loop {
                    match rx.recv_timeout(Duration::from_millis(8)) {
                        Ok(pcm) => {
                            if queue.is_empty() {
                                since = Instant::now();
                            }
                            queue.extend(pcm);
                            while let Ok(more) = rx.try_recv() {
                                queue.extend(more);
                            }
                            if queue.len() > MOST {
                                queue.drain(..queue.len() - START);
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => {
                            let _ = client.Stop();
                            return Ok(());
                        }
                    }
                    let waited = !queue.is_empty() && since.elapsed() > Duration::from_millis(150);
                    playing = playing || queue.len() >= START || waited;
                    let n = (room.saturating_sub(client.GetCurrentPadding()?) as usize).min(queue.len());
                    if playing && n > 0 {
                        let to = std::slice::from_raw_parts_mut(out.GetBuffer(n as u32)? as *mut i16, n);
                        to.iter_mut().zip(queue.drain(..n)).for_each(|(t, s)| *t = s);
                        out.ReleaseBuffer(n as u32, 0)?;
                    }
                    if queue.is_empty() && client.GetCurrentPadding()? == 0 {
                        playing = false;
                    }
                    if checked.elapsed() > Duration::from_secs(1) {
                        checked = Instant::now();
                        if default_device(eRender)?.1 != id {
                            continue 'device; // headphones plugged in…
                        }
                    }
                }
            }
        })
        .map_err(|e| e.message())
    }

    pub fn record(stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> Result<(), String> {
        with_com(|| unsafe {
            let (mic, _) = default_device(eCapture)?;
            // says at once when Windows does not allow the microphone
            drop(open(&mic)?);
            match no_echo(stop, sink) {
                Ok(()) => Ok(()),
                Err(e) => {
                    info!("voice: no echo removal ({}), using the plain microphone", e.message());
                    plain(&mic, stop, sink)
                }
            }
        })
        .map_err(|e| match e.code().0 as u32 {
            0x8007_0490 => "this computer has no microphone".to_string(),
            0x8007_0005 => "Windows blocks it: allow desktop apps in Settings → Privacy → Microphone".to_string(),
            _ => e.message(),
        })
    }

    #[implement(IMediaBuffer)]
    struct Buffer {
        data: UnsafeCell<[i16; Buffer::SAMPLES]>,
        bytes: UnsafeCell<u32>,
    }

    impl Buffer {
        const SAMPLES: usize = RATE as usize / 10; // 100 ms
        const BYTES: u32 = Buffer::SAMPLES as u32 * 2;
    }

    impl IMediaBuffer_Impl for Buffer_Impl {
        fn SetLength(&self, n: u32) -> WinResult<()> {
            unsafe { *self.bytes.get() = n.min(Buffer::BYTES) };
            Ok(())
        }
        fn GetMaxLength(&self) -> WinResult<u32> {
            Ok(Buffer::BYTES)
        }
        fn GetBufferAndLength(&self, data: *mut *mut u8, len: *mut u32) -> WinResult<()> {
            unsafe {
                if !data.is_null() {
                    *data = self.data.get().cast();
                }
                if !len.is_null() {
                    *len = *self.bytes.get();
                }
            }
            Ok(())
        }
    }

    /// Windows' own voice filter: takes what the speakers play (the other person) out of the
    /// microphone, removes noise and evens out the level. It opens both devices itself.
    unsafe fn no_echo(stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> WinResult<()> {
        unsafe {
            let (speakers, speakers_id) = default_device(eRender)?;
            let mic_id = default_device(eCapture)?.1;
            // it refuses to work while nothing is playing, so play silence
            let quiet = open(&speakers)?;
            let quiet_out: IAudioRenderClient = quiet.GetService()?;
            let size = quiet.GetBufferSize()?;
            let keep_quiet = || -> WinResult<()> {
                let n = size - quiet.GetCurrentPadding()?;
                if n > 0 {
                    quiet_out.GetBuffer(n)?;
                    quiet_out.ReleaseBuffer(n, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
                }
                Ok(())
            };
            keep_quiet()?;
            quiet.Start()?;

            let filter: IMediaObject = CoCreateInstance(&CWMAudioAEC, None, CLSCTX_INPROC_SERVER)?;
            // MFPKEY_WMAAECMA_SYSTEM_MODE = SINGLE_CHANNEL_AEC
            let mode = PROPERTYKEY { fmtid: GUID::from_u128(0x6f52c567_0360_4bd2_9617_ccbf1421c939), pid: 2 };
            filter.cast::<IPropertyStore>()?.SetValue(&mode, &PROPVARIANT::from(0i32))?;
            let mut format = FORMAT;
            let kind = DMO_MEDIA_TYPE {
                majortype: MEDIATYPE_Audio,
                subtype: MEDIASUBTYPE_PCM,
                bFixedSizeSamples: true.into(),
                bTemporalCompression: false.into(),
                lSampleSize: 2,
                formattype: FORMAT_WaveFormatEx,
                pUnk: ManuallyDrop::new(None),
                cbFormat: size_of::<WAVEFORMATEX>() as u32,
                pbFormat: std::ptr::from_mut(&mut format).cast(),
            };
            filter.SetOutputType(0, Some(&kind), 0)?;
            filter.AllocateStreamingResources()?;

            let buffer: IMediaBuffer =
                Buffer { data: UnsafeCell::new([0; Buffer::SAMPLES]), bytes: UnsafeCell::new(0) }.into();
            let mut out = [DMO_OUTPUT_DATA_BUFFER { pBuffer: ManuallyDrop::new(Some(buffer.clone())), ..Default::default() }];
            let mut checked = Instant::now();
            let mut run = || -> WinResult<()> {
                while !stop.load(Ordering::Relaxed) {
                    if checked.elapsed() > Duration::from_secs(1) {
                        checked = Instant::now();
                        if default_device(eCapture)?.1 != mic_id || default_device(eRender)?.1 != speakers_id {
                            break;
                        }
                    }
                    keep_quiet()?;
                    loop {
                        buffer.SetLength(0)?;
                        out[0].dwStatus = 0;
                        let mut status = 0;
                        filter.ProcessOutput(0, &mut out, &mut status)?;
                        let (mut data, mut len) = (std::ptr::null_mut(), 0);
                        buffer.GetBufferAndLength(Some(&mut data), Some(&mut len))?;
                        if len > 0 {
                            sink(std::slice::from_raw_parts(data as *const i16, len as usize / 2));
                        }
                        if out[0].dwStatus & DMO_OUTPUT_DATA_BUFFERF_INCOMPLETE.0 as u32 == 0 {
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(())
            };
            let r = run();
            let _ = filter.FreeStreamingResources();
            let _ = quiet.Stop();
            ManuallyDrop::drop(&mut out[0].pBuffer);
            r
        }
    }

    unsafe fn plain(mic: &IMMDevice, stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> WinResult<()> {
        unsafe {
            let client = open(mic)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            let id = default_device(eCapture)?.1;
            let mut checked = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                while capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                    capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        sink(&vec![0; n as usize]);
                    } else {
                        sink(std::slice::from_raw_parts(data as *const i16, n as usize));
                    }
                    capture.ReleaseBuffer(n)?;
                }
                if checked.elapsed() > Duration::from_secs(1) {
                    checked = Instant::now();
                    if default_device(eCapture)?.1 != id {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            let _ = client.Stop();
            Ok(())
        }
    }
}

// ----------------------------------------------------------- not there yet ---
#[cfg(not(windows))]
mod system {
    use super::*;

    const WHY: &str = "voice calls work on Windows only for now";

    pub fn speakers_silent() -> Option<&'static str> {
        None
    }
    pub fn mic_muted() -> bool {
        false
    }
    pub fn play(_: &Receiver<Vec<i16>>) -> Result<(), String> {
        Err(WHY.into())
    }
    pub fn record(_: &AtomicBool, _: &mut dyn FnMut(&[i16])) -> Result<(), String> {
        Err(WHY.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_survives_the_trip_and_pauses_are_not_sent() {
        let pcm: Vec<i16> = (0..PACKET * 10).map(|i| ((i as f32 * 0.2).sin() * 8000.0) as i16).collect();
        let (mut enc, mut got, mut sent) = (Encoder::default(), Vec::new(), 0);
        for part in pcm.chunks(441) {
            enc.push(part, |p| got.extend(decode(&p).unwrap()));
        }
        assert_eq!(got.len(), pcm.len());
        let (mut signal, mut noise) = (0f64, 0f64);
        for (a, b) in pcm.iter().zip(&got).skip(PACKET) {
            signal += (*a as f64).powi(2);
            noise += (*a as f64 - *b as f64).powi(2);
        }
        assert!(signal / noise > 100.0, "{}", signal / noise);
        enc.push(&vec![0; PACKET * 100], |_| sent += 1);
        assert_eq!(sent, HANG_PACKETS);
    }

    #[test]
    fn bad_packets_are_refused() {
        let good = Encoder::default().packet(&[0; PACKET]);
        assert!(decode(&good).is_some());
        assert!(decode(&[]).is_none());
        assert!(decode(&good[..good.len() - 1]).is_none());
        for (at, v) in [(0, 2), (1, 2), (2, 9), (7, 1), (10, 89)] {
            let mut b = good.clone();
            b[at] = v;
            assert!(decode(&b).is_none(), "byte {at}");
        }
    }
}
