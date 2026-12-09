//! Linux on Wayland (the default on Ubuntu, Fedora, Debian…): screen and input go through
//! the desktop's own "Remote Desktop" portal (xdg-desktop-portal: GNOME, KDE Plasma…).
//!
//! On X11 none of this is used: screenshots (xcap) and XTest input (enigo) just work there.
//! Wayland does not let apps read the screen or send input on their own, so:
//! - the desktop shows its "Allow remote interaction / screen sharing?" dialog once,
//! - frames then arrive as a PipeWire video stream (fast, only when the screen changes),
//! - mouse and keyboard are sent with the portal's Notify* calls.
//! A restore token is saved, so on desktops that support it (GNOME 46+, Plasma 6) the
//! dialog is not shown again after the first time.
//! Desktops without the Remote Desktop portal (e.g. wlroots / Sway) fall back to the
//! ScreenCast portal: the screen can be watched, but not controlled.
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ashpd::desktop::remote_desktop::{
    Axis, DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions,
};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, Session};
use tracing::{info, warn};

/// Is this a Wayland session? (Then the portal is the only way to see and control the screen.)
pub fn active() -> bool {
    static ACTIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIVE.get_or_init(|| {
        if std::env::var_os("ACCESSNOW_FORCE_X11").is_some() {
            return false;
        }
        std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty())
    })
}

// --------------------------------------------------------------- state ---

pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// tightly packed RGBA
    pub rgba: Vec<u8>,
}

/// Latest frame of one monitor, written by the PipeWire thread.
#[derive(Default)]
struct Slot {
    frame: Mutex<Option<Arc<Frame>>>,
    seq: AtomicU64,
    /// Frames are only copied while someone asked for them recently (ms since START).
    wanted_until: AtomicU64,
}

/// One shared monitor, in the compositor's (logical) coordinates.
pub struct Screen {
    node: u32,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    slot: Arc<Slot>,
}

enum Sess {
    Remote(RemoteDesktop, Session<RemoteDesktop>),
    View(Session<Screencast>),
}

struct Portal {
    sess: Sess,
    screens: Vec<Screen>,
    keyboard: bool,
    pointer: bool,
    /// the desktop draws the pointer into the video
    cursor_embedded: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// not asked yet
    Idle,
    /// the desktop is showing its permission dialog
    Asking,
    /// sharing works; `control` = mouse and keyboard work too
    Ready { control: bool },
    /// refused, stopped from the desktop's indicator, or no portal
    Failed(String),
}

struct State {
    status: Status,
    portal: Option<Arc<Portal>>,
    last_try: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State { status: Status::Idle, portal: None, last_try: None });
static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

/// Is the pointer drawn into the shared picture?
pub fn cursor_in_frame() -> bool {
    portal().is_some_and(|p| p.cursor_embedded)
}

fn portal() -> Option<Arc<Portal>> {
    STATE.lock().unwrap().portal.clone()
}

fn token_path() -> std::path::PathBuf {
    crate::config::config_dir().join("wayland-restore-token")
}

/// Ask the desktop for screen sharing + remote control (shows its dialog, unless a saved
/// permission is still valid). Does nothing while asking or when it already works.
pub fn start() {
    {
        let mut st = STATE.lock().unwrap();
        if matches!(st.status, Status::Asking | Status::Ready { .. }) {
            return;
        }
        st.status = Status::Asking;
        st.last_try = Some(Instant::now());
    }
    std::thread::Builder::new()
        .name("portal".into())
        .spawn(|| {
            let mut r = pollster::block_on(open());
            // Started at login: the desktop's portal service may not be up yet. Try again a few
            // times, but never after the user said no.
            for _ in 0..4 {
                let refused = matches!(&r, Err(e) if e.contains("not allowed"));
                let early = START.get_or_init(Instant::now).elapsed() < Duration::from_secs(90);
                if r.is_ok() || refused || !early {
                    break;
                }
                std::thread::sleep(Duration::from_secs(5));
                r = pollster::block_on(open());
            }
            let mut st = STATE.lock().unwrap();
            match r {
                Ok((portal, fd)) => {
                    let control = portal.keyboard || portal.pointer;
                    info!("Wayland: sharing {} screen(s), remote control: {control}", portal.screens.len());
                    let portal = Arc::new(portal);
                    st.status = Status::Ready { control };
                    st.portal = Some(portal.clone());
                    drop(st);
                    spawn_pipewire(portal, fd);
                }
                Err(e) => {
                    warn!("Wayland screen sharing: {e}");
                    st.status = Status::Failed(e);
                    st.portal = None;
                }
            }
        })
        .ok();
}

/// Like `start`, but never asks more than once a minute (used when a viewer connects).
pub fn ensure() {
    let recent = STATE.lock().unwrap().last_try.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
    if !recent || status() == Status::Idle {
        start();
    }
}

fn stopped(why: &str) {
    let mut st = STATE.lock().unwrap();
    if let Some(p) = st.portal.take() {
        warn!("Wayland screen sharing ended: {why}");
        st.status = Status::Failed(why.into());
        // end the session too, so the desktop's "sharing" indicator goes away
        std::thread::spawn(move || {
            let _ = pollster::block_on(async {
                match &p.sess {
                    Sess::Remote(_, s) => s.close().await,
                    Sess::View(s) => s.close().await,
                }
            });
        });
    }
}

/// Monitors being shared: (left, top, width, height) in the compositor's coordinates.
pub fn screens() -> Vec<(i32, i32, u32, u32)> {
    portal().map(|p| p.screens.iter().map(|s| (s.left, s.top, s.width, s.height)).collect()).unwrap_or_default()
}

/// The latest frame of monitor `i` and its sequence number (changes with every new frame).
pub fn frame(i: usize) -> Result<Option<(u64, Arc<Frame>)>, String> {
    let Some(p) = portal() else {
        return Err(match status() {
            Status::Asking => "waiting for screen sharing to be allowed on that computer".into(),
            Status::Failed(e) => e,
            _ => "screen sharing is not started".into(),
        });
    };
    let s = p.screens.get(i).or_else(|| p.screens.first()).ok_or("no screen shared")?;
    s.slot.wanted_until.store(now_ms() + 2000, Ordering::Relaxed);
    let f = s.slot.frame.lock().unwrap().clone();
    Ok(f.map(|f| (s.slot.seq.load(Ordering::Relaxed), f)))
}

// ---------------------------------------------------------------- open ---

async fn open() -> Result<(Portal, std::os::fd::OwnedFd), String> {
    let token = std::fs::read_to_string(token_path()).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    match open_remote(token.as_deref()).await {
        Ok(r) => Ok(r),
        Err(e) if e.starts_with("cancelled") => Err("Screen sharing was not allowed on this computer".into()),
        Err(e) => {
            // e.g. wlroots desktops have only the ScreenCast portal: watching still works
            warn!("Remote Desktop portal unavailable ({e}); trying view-only screen sharing");
            open_view_only(token.as_deref()).await.map_err(|e2| {
                if e2.starts_with("cancelled") {
                    "Screen sharing was not allowed on this computer".into()
                } else {
                    format!("This desktop does not offer screen sharing to apps ({e2}). \
                             Choose an \"Xorg\" session on the login screen instead.")
                }
            })
        }
    }
}

fn err(e: ashpd::Error) -> String {
    match e {
        ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled) => "cancelled".into(),
        e => e.to_string(),
    }
}

/// The pointer drawn into the picture, so the viewer sees where it is
/// (None: leave the desktop's default).
async fn cursor_mode(sc: &Screencast) -> Option<CursorMode> {
    match sc.available_cursor_modes().await {
        Ok(m) if m.contains(CursorMode::EMBEDDED) => Some(CursorMode::EMBEDDED),
        _ => None,
    }
}

async fn open_remote(token: Option<&str>) -> Result<(Portal, std::os::fd::OwnedFd), String> {
    let rd = RemoteDesktop::new().await.map_err(err)?;
    let sc = Screencast::new().await.map_err(err)?;
    let session = rd.create_session(Default::default()).await.map_err(err)?;
    let mut opts = SelectDevicesOptions::default().set_devices(DeviceType::KEYBOARD | DeviceType::POINTER);
    if rd.version() >= 2 {
        // remember the choice, so the dialog is not shown at every start
        opts = opts.set_persist_mode(PersistMode::ExplicitlyRevoked).set_restore_token(token);
    }
    rd.select_devices(&session, opts).await.map_err(err)?.response().map_err(err)?;
    let cursor = cursor_mode(&sc).await;
    let src = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        .set_multiple(true)
        .set_cursor_mode(cursor);
    sc.select_sources(&session, src).await.map_err(err)?.response().map_err(err)?;
    let started = rd.start(&session, None, Default::default()).await.map_err(err)?.response().map_err(err)?;
    if let Some(t) = started.restore_token() {
        save_token(t);
    }
    let screens = to_screens(started.streams());
    if screens.is_empty() {
        return Err("no screen was chosen".into());
    }
    let fd = sc.open_pipe_wire_remote(&session, Default::default()).await.map_err(err)?;
    let dev = started.devices();
    Ok((
        Portal {
            keyboard: dev.contains(DeviceType::KEYBOARD),
            pointer: dev.contains(DeviceType::POINTER),
            cursor_embedded: cursor.is_some(),
            sess: Sess::Remote(rd, session),
            screens,
        },
        fd,
    ))
}

async fn open_view_only(token: Option<&str>) -> Result<(Portal, std::os::fd::OwnedFd), String> {
    let sc = Screencast::new().await.map_err(err)?;
    let session = sc.create_session(Default::default()).await.map_err(err)?;
    let cursor = cursor_mode(&sc).await;
    let mut src = SelectSourcesOptions::default()
        .set_sources(SourceType::MONITOR)
        .set_multiple(true)
        .set_cursor_mode(cursor);
    if sc.version() >= 4 {
        src = src.set_persist_mode(PersistMode::ExplicitlyRevoked).set_restore_token(token);
    }
    sc.select_sources(&session, src).await.map_err(err)?.response().map_err(err)?;
    let started = sc.start(&session, None, Default::default()).await.map_err(err)?.response().map_err(err)?;
    if let Some(t) = started.restore_token() {
        save_token(t);
    }
    let screens = to_screens(started.streams());
    if screens.is_empty() {
        return Err("no screen was chosen".into());
    }
    let fd = sc.open_pipe_wire_remote(&session, Default::default()).await.map_err(err)?;
    Ok((Portal { sess: Sess::View(session), screens, keyboard: false, pointer: false, cursor_embedded: cursor.is_some() }, fd))
}

fn save_token(t: &str) {
    let p = token_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&p, t);
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
}

fn to_screens(streams: &[ashpd::desktop::screencast::Stream]) -> Vec<Screen> {
    let mut x = 0;
    let mut v: Vec<Screen> = streams
        .iter()
        .map(|s| {
            let (w, h) = s.size().unwrap_or((1920, 1080));
            // the position is missing on some desktops: then lay the screens out side by side
            let (left, top) = s.position().unwrap_or((x, 0));
            x = left + w;
            Screen { node: s.pipe_wire_node_id(), left, top, width: w.max(1) as u32, height: h.max(1) as u32, slot: Arc::default() }
        })
        .collect();
    // primary-ish first: the one at the top-left of the layout
    v.sort_by_key(|s| (s.left != 0 || s.top != 0, s.top, s.left));
    v
}

// ------------------------------------------------------------ pipewire ---

fn spawn_pipewire(portal: Arc<Portal>, fd: std::os::fd::OwnedFd) {
    std::thread::Builder::new()
        .name("pipewire".into())
        .spawn(move || {
            if let Err(e) = run_pipewire(&portal, fd) {
                stopped(&format!("video stream failed: {e}"));
            }
        })
        .ok();
}

struct StreamData {
    format: pipewire::spa::param::video::VideoInfoRaw,
    slot: Arc<Slot>,
    /// when a frame was last kept (ms since START)
    stored_at: u64,
}

fn run_pipewire(portal: &Portal, fd: std::os::fd::OwnedFd) -> Result<(), String> {
    use pipewire::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
    use pipewire::spa::param::video::VideoFormat;
    use pipewire::spa::param::{format_utils, ParamType};
    use pipewire::spa::pod::{self, serialize::PodSerializer, Pod};
    use pipewire::spa::utils::{Direction, Fraction, Rectangle, SpaTypes};
    use pipewire::stream::{StreamFlags, StreamRc, StreamState};

    pipewire::init();
    let e = |e: pipewire::Error| e.to_string();
    let main_loop = pipewire::main_loop::MainLoopRc::new(None).map_err(e)?;
    let context = pipewire::context::ContextRc::new(&main_loop, None).map_err(e)?;
    let core = context.connect_fd_rc(fd, None).map_err(e)?;

    let mut keep = Vec::new();
    for screen in &portal.screens {
        let stream = StreamRc::new(
            core.clone(),
            "AccessNow",
            pipewire::properties::properties! {
                *pipewire::keys::MEDIA_TYPE => "Video",
                *pipewire::keys::MEDIA_CATEGORY => "Capture",
                *pipewire::keys::MEDIA_ROLE => "Screen",
            },
        )
        .map_err(e)?;
        let ml = main_loop.clone();
        let listener = stream
            .add_local_listener_with_user_data(StreamData { format: Default::default(), slot: screen.slot.clone(), stored_at: 0 })
            .state_changed(move |_, _, old, new| match new {
                StreamState::Error(msg) => {
                    stopped(&format!("Screen sharing stopped ({msg})"));
                    ml.quit();
                }
                // e.g. "Stop sharing" in the desktop's top bar
                StreamState::Unconnected if !matches!(old, StreamState::Connecting) => {
                    stopped("Screen sharing was stopped on this computer");
                    ml.quit();
                }
                _ => {}
            })
            .param_changed(|_, d, id, param| {
                let Some(param) = param else { return };
                if id != ParamType::Format.as_raw() {
                    return;
                }
                if let Ok((MediaType::Video, MediaSubtype::Raw)) = format_utils::parse_format(param) {
                    let _ = d.format.parse(param);
                }
            })
            .process(|stream, d| {
                let Some(mut buffer) = stream.dequeue_buffer() else { return };
                // Nobody watching: keep only about one frame a second. The desktop only sends a
                // new frame when the screen changes, so the last one must stay current for a
                // viewer who connects while the screen is still.
                let now = now_ms();
                if d.slot.wanted_until.load(Ordering::Relaxed) < now && now.saturating_sub(d.stored_at) < 1000 {
                    return;
                }
                let datas = buffer.datas_mut();
                let Some(data) = datas.first_mut() else { return };
                let size = d.format.size();
                let (w, h) = (size.width as usize, size.height as usize);
                if data.chunk().size() == 0 {
                    return; // e.g. only the pointer moved (no picture in this buffer)
                }
                let (stride, offset) = (data.chunk().stride().max(0) as usize, data.chunk().offset() as usize);
                let stride = if stride == 0 { w * 4 } else { stride };
                let Some(bytes) = data.data() else { return };
                if w == 0 || h == 0 || bytes.len() < offset + stride * (h - 1) + w * 4 {
                    return;
                }
                let bgr = match d.format.format() {
                    VideoFormat::BGRx | VideoFormat::BGRA => true,
                    VideoFormat::RGBx | VideoFormat::RGBA => false,
                    _ => return,
                };
                let mut rgba = Vec::with_capacity(w * h * 4);
                for row in 0..h {
                    let s = offset + row * stride;
                    rgba.extend_from_slice(&bytes[s..s + w * 4]);
                }
                for px in rgba.chunks_exact_mut(4) {
                    if bgr {
                        px.swap(0, 2);
                    }
                    px[3] = 255;
                }
                *d.slot.frame.lock().unwrap() = Some(Arc::new(Frame { width: w as u32, height: h as u32, rgba }));
                d.stored_at = now;
                d.slot.seq.fetch_add(1, Ordering::Relaxed);
            })
            .register()
            .map_err(e)?;

        let obj = pod::object!(
            SpaTypes::ObjectParamFormat,
            ParamType::EnumFormat,
            pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
            pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
            pod::property!(
                FormatProperties::VideoFormat,
                Choice,
                Enum,
                Id,
                VideoFormat::BGRx,
                VideoFormat::BGRx,
                VideoFormat::BGRA,
                VideoFormat::RGBx,
                VideoFormat::RGBA
            ),
            pod::property!(
                FormatProperties::VideoSize,
                Choice,
                Range,
                Rectangle,
                Rectangle { width: 1920, height: 1080 },
                Rectangle { width: 1, height: 1 },
                Rectangle { width: 16384, height: 16384 }
            ),
            pod::property!(
                FormatProperties::VideoFramerate,
                Choice,
                Range,
                Fraction,
                Fraction { num: 30, denom: 1 },
                Fraction { num: 0, denom: 1 },
                Fraction { num: 60, denom: 1 }
            ),
        );
        let bytes = PodSerializer::serialize(Cursor::new(Vec::new()), &pod::Value::Object(obj))
            .map_err(|e| format!("{e:?}"))?
            .0
            .into_inner();
        let mut params = [Pod::from_bytes(&bytes).ok_or("bad video format")?];
        stream
            .connect(Direction::Input, Some(screen.node), StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS, &mut params)
            .map_err(e)?;
        keep.push((stream, listener));
    }
    main_loop.run();
    drop(keep);
    Ok(())
}

// --------------------------------------------------------------- input ---

/// What is held down, so it can all be let go when the viewer leaves.
#[derive(Default)]
pub struct Held {
    keys: HashMap<String, WlKey>,
    buttons: Vec<i32>,
}

#[derive(Clone, Copy)]
enum WlKey {
    Code(i32),
    Sym(i32),
}

fn block<F: std::future::Future<Output = Result<(), ashpd::Error>>>(f: F) -> Result<(), String> {
    pollster::block_on(f).map_err(|e| e.to_string())
}

/// Mouse / keyboard from the viewer, through the portal. Coordinates are absolute, in the
/// compositor's layout (the same as `screens()`).
pub fn apply(cmd: crate::input::Cmd, held: &mut Held) -> Result<(), String> {
    use crate::input::Cmd;
    let Some(p) = portal() else { return Ok(()) };
    let Sess::Remote(rd, s) = &p.sess else { return Ok(()) };
    match cmd {
        Cmd::Move(x, y) if p.pointer => {
            let sc = p
                .screens
                .iter()
                .find(|m| x >= m.left && y >= m.top && x < m.left + m.width as i32 && y < m.top + m.height as i32)
                .or_else(|| p.screens.first());
            if let Some(m) = sc {
                let lx = (x - m.left).clamp(0, m.width as i32 - 1) as f64;
                let ly = (y - m.top).clamp(0, m.height as i32 - 1) as f64;
                block(rd.notify_pointer_motion_absolute(s, m.node, lx, ly, Default::default()))?;
                // On an outer edge (no other screen beyond it) push against it, like a real
                // mouse: that is what opens a hidden dock or a hot corner.
                let (w, h) = (m.width as i32, m.height as i32);
                let screen_at = |px: i32, py: i32| {
                    p.screens.iter().any(|o| px >= o.left && py >= o.top && px < o.left + o.width as i32 && py < o.top + o.height as i32)
                };
                let push = crate::input::EDGE_PUSH;
                let dx = if lx <= 0.0 && !screen_at(m.left - 1, y) {
                    -push
                } else if lx >= (w - 1) as f64 && !screen_at(m.left + w, y) {
                    push
                } else {
                    0
                };
                let dy = if ly <= 0.0 && !screen_at(x, m.top - 1) {
                    -push
                } else if ly >= (h - 1) as f64 && !screen_at(x, m.top + h) {
                    push
                } else {
                    0
                };
                if dx != 0 || dy != 0 {
                    let _ = block(rd.notify_pointer_motion(s, dx as f64, dy as f64, Default::default()));
                }
            }
        }
        Cmd::Button(b, down) if p.pointer => {
            // Linux evdev codes: BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA
            let code = match b {
                1 => 0x112,
                2 => 0x111,
                3 => 0x113,
                4 => 0x114,
                _ => 0x110,
            };
            block(rd.notify_pointer_button(s, code, state(down), Default::default()))?;
            if down {
                held.buttons.push(code);
            } else {
                held.buttons.retain(|c| *c != code);
            }
        }
        Cmd::Scroll(dx, dy) if p.pointer => {
            // positive steps = down / right, like the browser's deltaY / deltaX
            if dy != 0 {
                block(rd.notify_pointer_axis_discrete(s, Axis::Vertical, dy, Default::default()))?;
            }
            if dx != 0 {
                block(rd.notify_pointer_axis_discrete(s, Axis::Horizontal, dx, Default::default()))?;
            }
        }
        Cmd::Key(code, key, down) if p.keyboard => {
            let k = if down { resolve(&code, &key) } else { held.keys.remove(&code).or_else(|| resolve(&code, &key)) };
            if let Some(k) = k {
                press(rd, s, k, down)?;
                if down {
                    held.keys.insert(code, k);
                }
            }
        }
        Cmd::Text(t) if p.keyboard => {
            for c in t.replace('\r', "").chars() {
                let k = match c {
                    '\n' => WlKey::Sym(0xFF0D),
                    '\t' => WlKey::Sym(0xFF09),
                    c => WlKey::Sym(keysym(c)),
                };
                press(rd, s, k, true)?;
                press(rd, s, k, false)?;
            }
        }
        Cmd::ReleaseAll => {
            for (_, k) in held.keys.drain() {
                let _ = press(rd, s, k, false);
            }
            for b in held.buttons.drain(..) {
                let _ = block(rd.notify_pointer_button(s, b, KeyState::Released, Default::default()));
            }
        }
        _ => {}
    }
    Ok(())
}

fn state(down: bool) -> KeyState {
    if down { KeyState::Pressed } else { KeyState::Released }
}

fn press(rd: &RemoteDesktop, s: &Session<RemoteDesktop>, k: WlKey, down: bool) -> Result<(), String> {
    match k {
        WlKey::Code(c) => block(rd.notify_keyboard_keycode(s, c, state(down), Default::default())),
        WlKey::Sym(c) => block(rd.notify_keyboard_keysym(s, c, state(down), Default::default())),
    }
}

/// X11 keysym of a character (Latin-1 directly, everything else as a Unicode keysym).
fn keysym(c: char) -> i32 {
    let u = c as u32;
    (if (0x20..=0x7E).contains(&u) || (0xA0..=0xFF).contains(&u) { u } else { 0x0100_0000 | u }) as i32
}

/// Browser `KeyboardEvent.code` -> Linux evdev key code. These are physical positions, so the
/// computer's own keyboard layout decides which character is typed (same as on Windows / macOS).
fn resolve(code: &str, key: &str) -> Option<WlKey> {
    const LETTERS: [i32; 26] = [
        30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, // A..M
        49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44, // N..Z
    ];
    const DIGITS: [i32; 10] = [11, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    const KEYPAD: [i32; 10] = [82, 79, 80, 81, 75, 76, 77, 71, 72, 73];
    let b = code.as_bytes();
    let k = match code {
        c if c.len() == 4 && c.starts_with("Key") && b[3].is_ascii_uppercase() => LETTERS[(b[3] - b'A') as usize],
        c if c.len() == 6 && c.starts_with("Digit") && b[5].is_ascii_digit() => DIGITS[(b[5] - b'0') as usize],
        c if c.len() == 7 && c.starts_with("Numpad") && b[6].is_ascii_digit() => KEYPAD[(b[6] - b'0') as usize],
        c if c.starts_with('F') && c[1..].parse::<i32>().is_ok_and(|n| (1..=24).contains(&n)) => {
            match c[1..].parse::<i32>().unwrap() {
                n @ 1..=10 => 58 + n,
                11 => 87,
                12 => 88,
                n => 170 + n, // F13 = 183 … F24 = 194
            }
        }
        "Escape" => 1, "Minus" => 12, "Equal" => 13, "Backspace" => 14, "Tab" => 15,
        "BracketLeft" => 26, "BracketRight" => 27, "Enter" => 28, "ControlLeft" => 29,
        "Semicolon" => 39, "Quote" => 40, "Backquote" => 41, "ShiftLeft" => 42, "Backslash" => 43,
        "Comma" => 51, "Period" => 52, "Slash" => 53, "ShiftRight" => 54, "NumpadMultiply" => 55,
        "AltLeft" => 56, "Space" => 57, "CapsLock" => 58, "NumLock" => 69, "ScrollLock" => 70,
        "NumpadSubtract" => 74, "NumpadAdd" => 78, "NumpadDecimal" => 83, "IntlBackslash" => 86,
        "IntlRo" => 89, "NumpadEnter" => 96, "ControlRight" => 97, "NumpadDivide" => 98,
        "PrintScreen" => 99, "AltRight" => 100, "Home" => 102, "ArrowUp" => 103, "PageUp" => 104,
        "ArrowLeft" => 105, "ArrowRight" => 106, "End" => 107, "ArrowDown" => 108, "PageDown" => 109,
        "Insert" => 110, "Delete" => 111, "AudioVolumeMute" => 113, "AudioVolumeDown" => 114,
        "AudioVolumeUp" => 115, "NumpadEqual" => 117, "Pause" => 119, "IntlYen" => 124,
        "MetaLeft" | "OSLeft" => 125, "MetaRight" | "OSRight" => 126, "ContextMenu" => 127,
        "MediaTrackNext" => 163, "MediaPlayPause" => 164, "MediaTrackPrevious" => 165, "MediaStop" => 166,
        _ => {
            let mut ch = key.chars();
            return match (ch.next(), ch.next()) {
                (Some(c), None) => Some(WlKey::Sym(keysym(c))),
                _ => None,
            };
        }
    };
    Some(WlKey::Code(k))
}
