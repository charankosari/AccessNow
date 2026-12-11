//! Sound sharing: records what this computer plays (never the microphone) and sends it to a viewer.
//!
//! Each system has its own way to record its output, always asked for as 48 kHz stereo:
//! - Windows: WASAPI loopback of the speakers, with their volume undone (so a computer that is
//!   turned down is still heard)
//! - macOS 13+: ScreenCaptureKit (covered by the Screen Recording permission)
//! - Linux: the sound server's monitor, through `parec` (PulseAudio and PipeWire)
//!
//! It is sent as IMA ADPCM, 4 bits per sample (about 49 KB/s, nothing while it is silent). The
//! browser decodes that in plain JavaScript, so it also works on http:// same-Wi-Fi addresses,
//! where browsers switch their Opus decoder off.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};

use crate::agent::Shared;

const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// Frames (one sample per channel) in a packet: 20 ms.
const PACKET: usize = 960;
/// Stop sending after this many silent packets in a row.
const SILENT_PACKETS: u32 = 10;

/// Records and sends until it is dropped.
pub struct Capture {
    stop: Arc<AtomicBool>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub fn start(out: mpsc::Sender<Message>, ui: Shared) -> Capture {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let spawned = std::thread::Builder::new().name("sound".into()).spawn(move || {
        info!("sound sharing: started");
        let mut enc = Encoder::default();
        let mut last_err: Option<String> = None;
        while !flag.load(Ordering::Relaxed) {
            let r = system::record(&flag, &mut |pcm| {
                if last_err.take().is_some() {
                    ui.lock().unwrap().sound_error = None;
                }
                // Connection too slow: drop this bit of sound instead of getting later and later.
                enc.push(pcm, |packet| {
                    let _ = out.try_send(Message::Binary(packet.into()));
                });
            });
            // Ok = stopped, or the default speakers changed: record the new ones
            if let Err(e) = r {
                if last_err.as_ref() != Some(&e) {
                    warn!("sound: {e}");
                    let m = json!({"type":"info","message":format!("Sound: {e}")});
                    let _ = out.try_send(Message::Text(m.to_string().into()));
                    ui.lock().unwrap().sound_error = Some(e.clone());
                    last_err = Some(e);
                }
                for _ in 0..20 {
                    if flag.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        ui.lock().unwrap().sound_error = None;
        info!("sound sharing: stopped");
    });
    if let Err(e) = spawned {
        warn!("sound thread: {e}");
    }
    Capture { stop }
}

// ----------------------------------------------------------- IMA ADPCM ---
const STEPS: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107,
    118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963,
    1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894,
    6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794,
    32767,
];
const INDEX: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];

/// State of one channel. Mirrored in web/app.js (`decodeSound`).
#[derive(Default, Clone, Copy)]
pub(crate) struct Adpcm {
    pub value: i32,
    pub index: i32,
}

impl Adpcm {
    pub fn encode(&mut self, sample: i16) -> u8 {
        let step = STEPS[self.index as usize];
        let diff = sample as i32 - self.value;
        let code = ((diff.abs() * 4 / step).min(7) as u8) | if diff < 0 { 8 } else { 0 };
        self.decode(code);
        code
    }

    pub fn decode(&mut self, code: u8) -> i16 {
        let step = STEPS[self.index as usize];
        let size = (2 * (code & 7) as i32 + 1) * step / 8;
        self.value = (self.value + if code & 8 != 0 { -size } else { size }).clamp(-32768, 32767);
        self.index = (self.index + INDEX[(code & 7) as usize]).clamp(0, 88);
        self.value as i16
    }
}

/// Cuts the recording into packets. Each one carries the decoder state it starts from, so a
/// dropped packet is only a short gap. Big-endian, like the video frames:
/// `[2] [channels] [frames u16] [rate u32]`, per channel `[value i16] [index u8] [0]`,
/// then one byte per frame (left in the low 4 bits, right in the high 4 bits).
#[derive(Default)]
struct Encoder {
    state: [Adpcm; CHANNELS],
    pending: Vec<i16>,
    silent: u32,
}

impl Encoder {
    fn push(&mut self, pcm: &[i16], mut send: impl FnMut(Vec<u8>)) {
        self.pending.extend_from_slice(pcm);
        let pending = std::mem::take(&mut self.pending);
        let mut packets = pending.chunks_exact(PACKET * CHANNELS);
        for p in &mut packets {
            let quiet = p.iter().all(|s| s.unsigned_abs() <= 1);
            self.silent = if quiet { self.silent.saturating_add(1) } else { 0 };
            if self.silent <= SILENT_PACKETS {
                send(self.packet(p));
            }
        }
        self.pending = packets.remainder().to_vec();
    }

    fn packet(&mut self, pcm: &[i16]) -> Vec<u8> {
        let mut b = Vec::with_capacity(16 + PACKET);
        b.extend([2, CHANNELS as u8]);
        b.extend((PACKET as u16).to_be_bytes());
        b.extend(RATE.to_be_bytes());
        for s in &self.state {
            b.extend((s.value as i16).to_be_bytes());
            b.extend([s.index as u8, 0]);
        }
        for f in pcm.chunks_exact(CHANNELS) {
            let (l, r) = (self.state[0].encode(f[0]), self.state[1].encode(f[1]));
            b.push(l | r << 4);
        }
        b
    }
}

#[cfg(any(windows, target_os = "macos", test))]
fn to_i16(s: f32) -> i16 {
    (s * 32767.0) as i16 // `as` clamps
}

// `record` blocks and hands 48 kHz stereo samples (left, right, left…) to `sink`, starting with an
// empty call once recording works. It returns when `stop` is set or the default output changed.

// ------------------------------------------------------------- Windows ---
#[cfg(windows)]
mod system {
    use super::*;
    use std::collections::VecDeque;
    use std::mem::ManuallyDrop;
    use std::time::Instant;
    use windows::core::{implement, Interface, Ref};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
    use windows::Win32::System::Com::*;
    use windows::Win32::System::Variant::VT_BLOB;

    pub fn record(stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> Result<(), String> {
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED);
            let r = loopback(stop, sink).map_err(|e| {
                // ERROR_NOT_FOUND
                if e.code().0 as u32 == 0x8007_0490 {
                    "that computer has no speakers or headphones to record".to_string()
                } else {
                    e.message()
                }
            });
            if com.is_ok() {
                CoUninitialize();
            }
            r
        }
    }

    unsafe fn device_id(d: &IMMDevice) -> windows::core::Result<String> {
        unsafe {
            let p = d.GetId()?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            Ok(s)
        }
    }

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Activated(std::sync::mpsc::SyncSender<()>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
        fn ActivateCompleted(&self, _op: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
            let _ = self.0.try_send(());
            Ok(())
        }
    }

    /// Windows 10 2004 and newer: what all programs play (except this one), recorded before the
    /// volume control, so it works on muted speakers. Only for when those can't be used: Windows
    /// leaves out every channel but front left and right here, and films have their voices in
    /// the centre one.
    unsafe fn programs() -> windows::core::Result<IAudioClient> {
        unsafe {
            let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: std::process::id(),
                        ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                    },
                },
            };
            let blob = BLOB { cbSize: size_of_val(&params) as u32, pBlobData: std::ptr::from_mut(&mut params).cast() };
            // not dropped: that would free `params`, which is on the stack
            let arg = ManuallyDrop::new(PROPVARIANT {
                Anonymous: PROPVARIANT_0 {
                    Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                        vt: VT_BLOB,
                        wReserved1: 0,
                        wReserved2: 0,
                        wReserved3: 0,
                        Anonymous: PROPVARIANT_0_0_0 { blob },
                    }),
                },
            });
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let done: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
            let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*arg), &done)?;
            // Windows reads `params` until it is done, so wait for that however long it takes
            let _ = rx.recv();
            let (mut status, mut client) = (windows::core::HRESULT(0), None);
            op.GetActivateResult(&mut status, &mut client)?;
            status.ok()?;
            let client: IAudioClient = client.ok_or_else(windows::core::Error::empty)?.cast()?;
            initialize(&client)?;
            Ok(client)
        }
    }

    /// Stereo floats: exact enough to make a recording from nearly silent speakers loud again.
    /// Windows converts from whatever the device uses.
    unsafe fn initialize(client: &IAudioClient) -> windows::core::Result<()> {
        let align = (CHANNELS * 4) as u16;
        let format = WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * align as u32,
            nBlockAlign: align,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000 /* 200 ms */, 0, &format, None) }
    }

    /// Undoes the volume of the speakers, which is already in what is recorded from them
    /// (unless the sound card applies it itself).
    struct Volume {
        control: Option<IAudioEndpointVolume>,
        /// `ENDPOINT_HARDWARE_SUPPORT_*`: what the sound card does itself, after the recording
        hardware: u32,
        recent: VecDeque<(Instant, f32)>,
    }

    impl Volume {
        unsafe fn new(device: &IMMDevice) -> Self {
            unsafe {
                let control: Option<IAudioEndpointVolume> = device.Activate(CLSCTX_ALL, None).ok();
                let hardware = control.as_ref().and_then(|c| c.QueryHardwareSupport().ok()).unwrap_or(0);
                Self { control, hardware, recent: VecDeque::new() }
            }
        }

        /// Muted in a way that leaves only silence to record.
        unsafe fn silenced(&self) -> bool {
            let muted = self.control.as_ref().and_then(|c| unsafe { c.GetMute() }.ok()).is_some_and(|m| m.as_bool());
            muted && self.hardware & 2 == 0
        }

        unsafe fn gain(&mut self) -> f32 {
            let db = match &self.control {
                Some(c) if self.hardware & 1 == 0 => unsafe { c.GetMasterVolumeLevel() }.unwrap_or(0.0),
                _ => 0.0,
            };
            self.gain_at(db, Instant::now())
        }

        /// Goes by the loudest setting of the last moments: sound from before the volume was
        /// turned down is still arriving, and would be a loud bang with the new gain.
        fn gain_at(&mut self, db: f32, now: Instant) -> f32 {
            self.recent.retain(|(t, _)| now.duration_since(*t) < Duration::from_millis(300));
            self.recent.push_back((now, db));
            let loudest = self.recent.iter().fold(f32::MIN, |m, (_, db)| m.max(*db));
            10f32.powf(-loudest / 20.0)
        }
    }

    unsafe fn loopback(stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> windows::core::Result<()> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let id = device_id(&device)?;
            let mut volume = Volume::new(&device);
            let silenced = volume.silenced();
            // a viewer's voice playing here must not go back to them: `programs` leaves it out
            let voice = crate::voice::playing();
            let programs = if silenced || voice { programs().ok() } else { None };
            let from_speakers = programs.is_none();
            let hush = from_speakers && voice; // Windows is too old for `programs`
            let client = match programs {
                Some(c) => {
                    info!("sound: recording the programs instead of the speakers");
                    c
                }
                None => {
                    let c: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                    initialize(&c)?;
                    c
                }
            };
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            sink(&[]);
            let mut checked = Instant::now();
            let mut pcm: Vec<i16> = Vec::new();
            while !stop.load(Ordering::Relaxed) && crate::voice::playing() == voice {
                let gain = if from_speakers { volume.gain() } else { 1.0 };
                // nothing arrives while nothing is playing
                while capture.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut::<u8>(), 0u32, 0u32);
                    capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let n = frames as usize * CHANNELS;
                    pcm.clear();
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() || hush {
                        pcm.resize(n, 0);
                    } else {
                        pcm.extend(std::slice::from_raw_parts(data as *const f32, n).iter().map(|s| to_i16(s * gain)));
                    }
                    sink(&pcm);
                    capture.ReleaseBuffer(frames)?;
                }
                // headphones plugged in, other speakers chosen, muted…
                if checked.elapsed() > Duration::from_millis(500) {
                    checked = Instant::now();
                    if volume.silenced() != silenced || device_id(&devices.GetDefaultAudioEndpoint(eRender, eConsole)?)? != id {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            let _ = client.Stop();
            Ok(())
        }
    }

    #[test]
    fn turning_the_volume_down_is_no_bang() {
        let mut v = Volume { control: None, hardware: 0, recent: VecDeque::new() };
        let t = Instant::now();
        let near = |a: f32, b: f32| assert!((a / b - 1.0).abs() < 0.001, "{a} {b}");
        near(v.gain_at(-20.0, t), 10.0);
        near(v.gain_at(-40.0, t + Duration::from_millis(100)), 10.0);
        near(v.gain_at(-40.0, t + Duration::from_millis(350)), 100.0);
        near(v.gain_at(0.0, t + Duration::from_millis(360)), 1.0); // louder: at once
    }
}

// --------------------------------------------------------------- Linux ---
#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{sync_channel, RecvTimeoutError};
    use std::time::Instant;

    /// The speakers in use, e.g. "alsa_output.pci-0000_00_1f.3.analog-stereo".
    fn default_sink() -> Option<String> {
        let out = Command::new("pactl").arg("info").env("LC_ALL", "C").output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.lines().find_map(|l| l.strip_prefix("Default Sink: ")).map(|s| s.trim().to_string())
    }

    pub fn record(stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> Result<(), String> {
        let speakers = default_sink();
        let source = speakers.as_ref().map_or("@DEFAULT_MONITOR@".to_string(), |s| format!("{s}.monitor"));
        let mut child = Command::new("parec")
            .args(["--raw", "--format=s16le", "--latency-msec=20", "--client-name=AccessNow", "--stream-name=Sound sharing"])
            .arg(format!("--rate={RATE}"))
            .arg(format!("--channels={CHANNELS}"))
            .arg(format!("--device={source}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => "install the \"pulseaudio-utils\" package on that computer".to_string(),
                _ => format!("parec: {e}"),
            })?;
        let mut stdout = child.stdout.take().expect("piped");
        let (tx, rx) = sync_channel::<Vec<u8>>(64);
        // reading blocks, so it has its own thread; it ends when parec does
        std::thread::spawn(move || {
            let mut buf = [0u8; 3840];
            while let Ok(n) = stdout.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let mut rest: Vec<u8> = Vec::new();
        let mut checked = Instant::now();
        let result = loop {
            if stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(bytes) => {
                    rest.extend(bytes);
                    let whole = rest.len() / 4 * 4;
                    let pcm: Vec<i16> = rest[..whole].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                    rest.drain(..whole);
                    sink(&pcm);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    let mut why = String::new();
                    if let Some(mut e) = child.stderr.take() {
                        let _ = e.read_to_string(&mut why);
                    }
                    let why = why.lines().next().unwrap_or("").trim().to_string();
                    break Err(if why.is_empty() { "the sound server stopped the recording".into() } else { why });
                }
            }
            if checked.elapsed() > Duration::from_secs(3) {
                checked = Instant::now();
                if speakers.is_some() && default_sink().is_some_and(|s| Some(s) != speakers) {
                    break Ok(());
                }
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        result
    }
}

// --------------------------------------------------------------- macOS ---
#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use block2::RcBlock;
    use dispatch2::{DispatchQueue, DispatchQueueAttr};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass};
    use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
    use objc2_core_foundation::CFRetained;
    use objc2_core_media::{CMBlockBuffer, CMSampleBuffer, CMTime};
    use objc2_foundation::{NSArray, NSError, NSObject};
    use objc2_screen_capture_kit::*;
    use std::ptr::NonNull;
    use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};

    const TIMEOUT: Duration = Duration::from_secs(5);

    /// `None` = the stream ended (e.g. the display was unplugged).
    type Tx = SyncSender<Option<Vec<i16>>>;

    /// An `AudioBufferList` with room for one buffer per channel.
    #[repr(C)]
    struct TwoBuffers {
        list: AudioBufferList,
        _second: AudioBuffer,
    }

    unsafe fn samples(buf: &CMSampleBuffer) -> Option<Vec<i16>> {
        unsafe {
            let mut room: TwoBuffers = std::mem::zeroed();
            let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
            let list = std::ptr::addr_of_mut!(room).cast::<AudioBufferList>();
            let status = buf.audio_buffer_list_with_retained_block_buffer(
                std::ptr::null_mut(),
                list,
                size_of::<TwoBuffers>(),
                None,
                None,
                0,
                &mut block,
            );
            // keeps the samples alive until the end of this function
            let _block = NonNull::new(block).map(|b| CFRetained::from_raw(b));
            if status != 0 {
                return None;
            }
            let count = ((*list).mNumberBuffers as usize).min(CHANNELS);
            let first = std::ptr::addr_of!((*list).mBuffers).cast::<AudioBuffer>();
            // 32-bit floats, one buffer per channel (or one with both channels interleaved)
            let plane = |i: usize| -> &[f32] {
                let b = &*first.add(i);
                if b.mData.is_null() {
                    return &[];
                }
                std::slice::from_raw_parts(b.mData as *const f32, b.mDataByteSize as usize / 4)
            };
            match count {
                2 => Some(plane(0).iter().zip(plane(1)).flat_map(|(l, r)| [to_i16(*l), to_i16(*r)]).collect()),
                1 if (*first).mNumberChannels == 2 => Some(plane(0).iter().map(|s| to_i16(*s)).collect()),
                1 => Some(plane(0).iter().flat_map(|s| [to_i16(*s); 2]).collect()),
                _ => None,
            }
        }
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "AccessNowSoundOutput"]
        #[ivars = Tx]
        struct Output;

        unsafe impl NSObjectProtocol for Output {}

        unsafe impl SCStreamOutput for Output {
            #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
            #[allow(non_snake_case)]
            unsafe fn stream_didOutputSampleBuffer_ofType(&self, _s: &SCStream, buf: &CMSampleBuffer, kind: SCStreamOutputType) {
                if kind == SCStreamOutputType::Audio {
                    if let Some(pcm) = unsafe { samples(buf) } {
                        let _ = self.ivars().try_send(Some(pcm));
                    }
                }
            }
        }

        unsafe impl SCStreamDelegate for Output {
            #[unsafe(method(stream:didStopWithError:))]
            #[allow(non_snake_case)]
            unsafe fn stream_didStopWithError(&self, _s: &SCStream, _e: &NSError) {
                let _ = self.ivars().try_send(None);
            }
        }
    );

    fn message(e: *mut NSError) -> Result<(), String> {
        if e.is_null() { Ok(()) } else { Err(unsafe { &*e }.localizedDescription().to_string()) }
    }

    fn shareable_content() -> Result<Retained<SCShareableContent>, String> {
        let (tx, rx) = sync_channel(1);
        let done = RcBlock::new(move |c: *mut SCShareableContent, e: *mut NSError| {
            let r = message(e).and_then(|()| unsafe { Retained::retain(c) }.ok_or("no screen to record from".to_string()));
            let _ = tx.try_send(r);
        });
        unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&done) };
        rx.recv_timeout(TIMEOUT).map_err(|_| "macOS did not answer".to_string())?
    }

    pub fn record(stop: &AtomicBool, sink: &mut dyn FnMut(&[i16])) -> Result<(), String> {
        let supported =
            AnyClass::get(c"SCStreamConfiguration").is_some_and(|c| c.instance_method(sel!(setCapturesAudio:)).is_some());
        if !supported {
            return Err("sharing sound needs macOS 13 or newer".into());
        }
        if !crate::macos::screen_recording_allowed() {
            return Err("allow Screen Recording for AccessNow in System Settings".into());
        }
        let content = shareable_content()?;
        let (tx, rx) = sync_channel(64);
        let output: Retained<Output> = {
            let this = Output::alloc().set_ivars(tx);
            unsafe { msg_send![super(this), init] }
        };
        let queue = DispatchQueue::new("AccessNowSound", DispatchQueueAttr::SERIAL);
        let stream = unsafe {
            let display = content.displays().firstObject().ok_or("no screen to record from")?;
            let filter = SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &display, &NSArray::new());
            let c = SCStreamConfiguration::new();
            c.setCapturesAudio(true);
            c.setSampleRate(RATE as isize);
            c.setChannelCount(CHANNELS as isize);
            // a stream always has a picture too; it isn't used, so keep it tiny and rare
            c.setWidth(2);
            c.setHeight(2);
            c.setMinimumFrameInterval(CMTime::new(1, 1));
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &filter,
                &c,
                Some(ProtocolObject::from_ref(&*output)),
            );
            stream
                .addStreamOutput_type_sampleHandlerQueue_error(
                    ProtocolObject::from_ref(&*output),
                    SCStreamOutputType::Audio,
                    Some(&queue),
                )
                .map_err(|e| e.localizedDescription().to_string())?;
            stream
        };
        let (started_tx, started) = sync_channel(1);
        let done = RcBlock::new(move |e: *mut NSError| {
            let _ = started_tx.try_send(message(e));
        });
        unsafe { stream.startCaptureWithCompletionHandler(Some(&done)) };
        started.recv_timeout(TIMEOUT).map_err(|_| "macOS did not start the recording".to_string())??;
        sink(&[]);
        // ScreenCaptureKit records the mix itself, so a change of speakers needs nothing here
        let result = loop {
            if stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Some(pcm)) => sink(&pcm),
                Err(RecvTimeoutError::Timeout) => {}
                Ok(None) | Err(RecvTimeoutError::Disconnected) => break Err("macOS stopped the recording".into()),
            }
        };
        let (stopped_tx, stopped) = sync_channel(1);
        let done = RcBlock::new(move |_: *mut NSError| {
            let _ = stopped_tx.try_send(());
        });
        unsafe { stream.stopCaptureWithCompletionHandler(Some(&done)) };
        let _ = stopped.recv_timeout(TIMEOUT);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize) -> Vec<i16> {
        (0..frames)
            .flat_map(|i| {
                let t = i as f32 / RATE as f32 * std::f32::consts::TAU;
                [to_i16((t * 440.0).sin() * 0.5), to_i16((t * 1000.0).sin() * 0.25)]
            })
            .collect()
    }

    #[test]
    fn packets_decode_on_their_own() {
        let pcm = tone(PACKET * 10);
        let mut enc = Encoder::default();
        let mut packets = Vec::new();
        // odd sizes, as the sound system delivers them
        for part in pcm.chunks(882) {
            enc.push(part, |p| packets.push(p));
        }
        assert_eq!(packets.len(), 10);
        let (mut signal, mut noise) = (0f64, 0f64);
        for (n, p) in packets.iter().enumerate().skip(2) {
            assert_eq!((p[0], p[1], p.len()), (2, 2, 16 + PACKET));
            let mut st = [0, 1].map(|c| Adpcm {
                value: i16::from_be_bytes([p[8 + c * 4], p[9 + c * 4]]) as i32,
                index: p[10 + c * 4] as i32,
            });
            for (i, b) in p[16..].iter().enumerate() {
                for (c, code) in [b & 15, b >> 4].into_iter().enumerate() {
                    let want = pcm[(n * PACKET + i) * 2 + c] as f64;
                    let got = st[c].decode(code) as f64;
                    signal += want * want;
                    noise += (want - got) * (want - got);
                }
            }
        }
        let snr = 10.0 * (signal / noise).log10();
        assert!(snr > 30.0, "signal to noise only {snr:.1} dB");
    }

    #[test]
    fn silence_is_not_sent() {
        let mut enc = Encoder::default();
        let mut sent = 0;
        enc.push(&vec![0; PACKET * CHANNELS * 100], |_| sent += 1);
        assert_eq!(sent, SILENT_PACKETS);
        enc.push(&tone(PACKET), |_| sent += 1);
        assert_eq!(sent, SILENT_PACKETS + 1);
    }
}
