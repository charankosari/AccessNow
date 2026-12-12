//! Mouse / keyboard injection and clipboard, on one dedicated thread
//! (the OS input APIs are happiest when used from a single thread).
use enigo::{Axis, Button, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use tokio::sync::oneshot;
use tracing::warn;

use crate::capture::Geom;

pub enum Cmd {
    Move(i32, i32),
    /// The pointer is on this screen edge (-1 / 1 per axis): push against it (Linux X11;
    /// Wayland and macOS push from the move itself).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Push(i32, i32),
    Button(u8, bool),
    Scroll(i32, i32),
    Key(String, String, bool),
    Text(String),
    ReleaseAll,
    ClipGet(oneshot::Sender<Result<String, String>>),
    ClipSet(String, oneshot::Sender<Result<(), String>>),
}

/// `Cmd::ClipGet` error when the clipboard is empty or holds something else (e.g. a picture).
pub const CLIP_NO_TEXT: &str = "there is no text to copy";

#[derive(Clone)]
pub struct InputHandle {
    tx: mpsc::Sender<Cmd>,
    cursor: Arc<AtomicI64>,
}

impl InputHandle {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn to_abs(geom: &Geom, nx: f64, ny: f64) -> (i32, i32) {
        let nx = nx.clamp(0.0, 1.0);
        let ny = ny.clamp(0.0, 1.0);
        (
            geom.left + (nx * (geom.width.max(1) - 1) as f64).round() as i32,
            geom.top + (ny * (geom.height.max(1) - 1) as f64).round() as i32,
        )
    }

    /// Cursor normalized to the given monitor, or None if it is elsewhere.
    pub fn cursor(&self, geom: &Geom) -> Option<(f64, f64)> {
        let v = self.cursor.load(Ordering::Relaxed);
        if v == i64::MIN || geom.width == 0 {
            return None;
        }
        let x = (v >> 32) as i32;
        let y = v as i32;
        let nx = (x - geom.left) as f64 / (geom.width.max(2) - 1) as f64;
        let ny = (y - geom.top) as f64 / (geom.height.max(2) - 1) as f64;
        if (0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny) {
            Some(((nx * 1e5).round() / 1e5, (ny * 1e5).round() / 1e5))
        } else {
            None
        }
    }
}

/// When a viewer last clicked or typed here (`clock_ms`, 0 = never).
static REMOTE_PRESS: AtomicI64 = AtomicI64::new(0);

fn clock_ms() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as i64 + 1
}

/// The click or key press that is being handled now may have come from a viewer.
pub fn pressed_remotely() -> bool {
    let at = REMOTE_PRESS.load(Ordering::SeqCst);
    at != 0 && clock_ms() - at < 2000
}

/// Counts the clicks and keys that Windows did not let through to an administrator's window,
/// so that the viewers can be told.
pub static ADMIN_BLOCKED: AtomicU64 = AtomicU64::new(0);

/// Windows lets a normal program neither click nor type in an administrator's window (Task
/// Manager, installers…). Worse, while such a window is in front, all its input is ignored, also
/// outside that window: the remote mouse seems dead. Another window may be put in front, though,
/// and then the rest works again.
#[cfg(windows)]
mod admin {
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT};
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// 0x2000 = normal, 0x3000 = administrator. None if Windows won't say (then it is above us).
    fn level(pid: u32) -> Option<u32> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut token = std::ptr::null_mut();
            let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0;
            CloseHandle(process);
            if !opened {
                return None;
            }
            let mut room = [0u64; 16];
            let mut len = 0;
            let got = GetTokenInformation(token, TokenIntegrityLevel, room.as_mut_ptr().cast(), size_of_val(&room) as u32, &mut len) != 0;
            CloseHandle(token);
            if !got {
                return None;
            }
            let sid = (*room.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            Some(*GetSidSubAuthority(sid, (*GetSidSubAuthorityCount(sid)).saturating_sub(1) as u32))
        }
    }

    fn above_us(window: HWND) -> bool {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            pid != 0 && level(pid).is_none_or(|l| level(GetCurrentProcessId()).is_some_and(|own| l > own))
        }
    }

    /// All our input is ignored at the moment.
    fn stuck() -> bool {
        unsafe {
            let front = GetForegroundWindow();
            !front.is_null() && above_us(front)
        }
    }

    fn bring_front(window: HWND) -> bool {
        unsafe { SetForegroundWindow(window) };
        // it takes a moment
        for _ in 0..20 {
            if !stuck() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Before a command is carried out: makes it possible if it can be. False = it can't work.
    /// `at` is where the viewer's pointer is (the real one does not move while we are stuck).
    pub fn prepare(cmd: &Cmd, at: Option<(i32, i32)>) -> bool {
        match cmd {
            Cmd::Button(_, true) | Cmd::Scroll(..) => {
                let Some((x, y)) = at else { return true };
                let target = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
                if !target.is_null() && above_us(target) {
                    return false;
                }
                if stuck() {
                    let free = (!target.is_null() && bring_front(target)) || bring_front(unsafe { GetShellWindow() });
                    unsafe { SetCursorPos(x, y) };
                    return free;
                }
                true
            }
            // Alt+Tab, Win+D…: the way out when the window covers the whole screen
            Cmd::Key(code, _, true) if code.starts_with("Alt") || code.starts_with("Meta") => {
                !stuck() || bring_front(unsafe { GetShellWindow() })
            }
            Cmd::Key(_, _, true) | Cmd::Text(_) => !stuck(),
            _ => true,
        }
    }
}

pub fn spawn() -> InputHandle {
    let (tx, rx) = mpsc::channel::<Cmd>();
    let cursor = Arc::new(AtomicI64::new(i64::MIN));
    let cur2 = cursor.clone();
    std::thread::Builder::new()
        .name("input".into())
        .spawn(move || run(rx, cur2))
        .expect("input thread");
    InputHandle { tx, cursor }
}

fn run(rx: mpsc::Receiver<Cmd>, cursor: Arc<AtomicI64>) {
    // Linux on Wayland: X11 input (through XWayland) would not reach Wayland apps, and newer
    // XWayland may even ask for permission for it. The portal is used instead.
    #[cfg(target_os = "linux")]
    let skip = crate::wayland::active();
    #[cfg(not(target_os = "linux"))]
    let skip = false;
    let mut enigo = if skip { None } else { match Enigo::new(&Settings::default()) {
        Ok(e) => Some(e),
        Err(e) => {
            warn!("input injection unavailable: {e}");
            None
        }
    } };
    // macOS: control needs the Accessibility permission. The first attempt above shows the
    // system prompt; keep trying quietly so control starts working as soon as it is granted.
    #[cfg(target_os = "macos")]
    let mut retry_at = std::time::Instant::now() + Duration::from_secs(2);
    let mut clip: Option<arboard::Clipboard> = None;
    let mut held: HashMap<String, Key> = HashMap::new();
    let mut buttons: Vec<Button> = Vec::new();
    // Linux on Wayland: input goes through the desktop's Remote Desktop portal instead
    #[cfg(target_os = "linux")]
    let wayland = crate::wayland::active();
    #[cfg(target_os = "linux")]
    let mut wl_held = crate::wayland::Held::default();
    let mut pending: Option<Cmd> = None;
    #[cfg(windows)]
    let mut pointer: Option<(i32, i32)> = None;
    loop {
        let cmd = match pending.take().map(Ok).unwrap_or_else(|| rx.recv_timeout(Duration::from_millis(25))) {
            Ok(c) => Some(c),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(_) => break,
        };
        // Only the newest of several queued mouse moves matters (each portal call is a
        // round trip on Wayland, so moves must not pile up behind each other).
        let cmd = match cmd {
            Some(Cmd::Move(mut x, mut y)) => {
                while let Ok(next) = rx.try_recv() {
                    match next {
                        Cmd::Move(nx, ny) => (x, y) = (nx, ny),
                        other => {
                            pending = Some(other);
                            break;
                        }
                    }
                }
                Some(Cmd::Move(x, y))
            }
            c => c,
        };
        #[cfg(target_os = "macos")]
        if enigo.is_none() && std::time::Instant::now() >= retry_at {
            retry_at = std::time::Instant::now() + Duration::from_secs(2);
            let quiet = Settings { open_prompt_to_get_permissions: false, ..Settings::default() };
            if let Ok(e) = Enigo::new(&quiet) {
                tracing::info!("Accessibility permission granted: remote control is on");
                enigo = Some(e);
            }
        }
        if let Some(cmd) = cmd {
            if matches!(cmd, Cmd::Button(..) | Cmd::Key(..) | Cmd::Text(_)) {
                REMOTE_PRESS.store(clock_ms(), Ordering::SeqCst);
            }
            #[cfg(windows)]
            {
                if let Cmd::Move(x, y) = cmd {
                    pointer = Some((x, y));
                }
                if !admin::prepare(&cmd, pointer) {
                    ADMIN_BLOCKED.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            }
            match cmd {
                Cmd::ClipGet(reply) => {
                    let r = clipboard(&mut clip).and_then(|c| c.get_text().map_err(|e| match e {
                        arboard::Error::ContentNotAvailable | arboard::Error::ConversionFailure => CLIP_NO_TEXT.to_string(),
                        e => e.to_string(),
                    }));
                    let _ = reply.send(r);
                }
                Cmd::ClipSet(text, reply) => {
                    let r = clipboard(&mut clip).and_then(|c| c.set_text(text).map_err(|e| e.to_string()));
                    let _ = reply.send(r);
                }
                #[cfg(target_os = "linux")]
                other if wayland => {
                    if let Err(err) = crate::wayland::apply(other, &mut wl_held) {
                        warn!("input: {err}");
                    }
                }
                other => {
                    if let Some(e) = enigo.as_mut() {
                        if let Err(err) = apply(e, other, &mut held, &mut buttons) {
                            warn!("input: {err}");
                        }
                    }
                }
            }
        }
        // Wayland: apps cannot read the pointer position (it is drawn into the picture instead)
        #[cfg(target_os = "linux")]
        if wayland {
            continue;
        }
        if let Some(pos) = location(enigo.as_ref()) {
            cursor.store(((pos.0 as i64) << 32) | (pos.1 as u32 as i64), Ordering::Relaxed);
        }
    }
}

/// A number that changes whenever the system clipboard changes, where the OS offers one
/// (Windows). Lets the clipboard watcher skip opening the clipboard when nothing changed,
/// so it never gets in the way of other programs. None = unknown, read it to find out.
pub fn clip_seq() -> Option<u32> {
    #[cfg(windows)]
    {
        Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() })
    }
    #[cfg(not(windows))]
    {
        None
    }
}

fn clipboard(c: &mut Option<arboard::Clipboard>) -> Result<&mut arboard::Clipboard, String> {
    if c.is_none() {
        *c = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
    }
    Ok(c.as_mut().unwrap())
}

fn apply(e: &mut Enigo, cmd: Cmd, held: &mut HashMap<String, Key>, buttons: &mut Vec<Button>) -> Result<(), String> {
    match cmd {
        Cmd::Move(x, y) => move_to(e, x, y)?,
        #[cfg(target_os = "linux")]
        Cmd::Push(dx, dy) => {
            // X11 relative moves can only go right / down: that covers a bottom dock
            let (dx, dy) = (dx.max(0) * EDGE_PUSH, dy.max(0) * EDGE_PUSH);
            if dx != 0 || dy != 0 {
                let _ = e.move_mouse(dx, dy, enigo::Coordinate::Rel);
            }
        }
        #[cfg(not(target_os = "linux"))]
        Cmd::Push(..) => {}
        Cmd::Button(b, down) => {
            let btn = match b {
                1 => Button::Middle,
                2 => Button::Right,
                3 => Button::Back,
                4 => Button::Forward,
                _ => Button::Left,
            };
            e.button(btn, if down { Direction::Press } else { Direction::Release }).map_err(|x| x.to_string())?;
            if down {
                buttons.push(btn);
            } else {
                buttons.retain(|b| *b != btn);
            }
        }
        Cmd::Scroll(dx, dy) => {
            // dy > 0 means "scroll down" (same sign as the browser's deltaY)
            if dy != 0 {
                e.scroll(dy, Axis::Vertical).map_err(|x| x.to_string())?;
            }
            if dx != 0 {
                e.scroll(dx, Axis::Horizontal).map_err(|x| x.to_string())?;
            }
        }
        Cmd::Key(code, key, down) => {
            if down {
                if let Some(k) = resolve(&code, &key) {
                    e.key(k, Direction::Press).map_err(|x| x.to_string())?;
                    held.insert(code, k);
                }
            } else if let Some(k) = held.remove(&code).or_else(|| resolve(&code, &key)) {
                e.key(k, Direction::Release).map_err(|x| x.to_string())?;
            }
        }
        Cmd::Text(t) => {
            for line in t.replace('\r', "").split_inclusive('\n') {
                let body = line.strip_suffix('\n');
                let text = body.unwrap_or(line);
                if !text.is_empty() {
                    e.text(text).map_err(|x| x.to_string())?;
                }
                if body.is_some() {
                    e.key(Key::Return, Direction::Click).map_err(|x| x.to_string())?;
                }
            }
        }
        Cmd::ReleaseAll => {
            for (_, k) in held.drain() {
                let _ = e.key(k, Direction::Release);
            }
            for b in buttons.drain(..) {
                let _ = e.button(b, Direction::Release);
            }
        }
        Cmd::ClipGet(_) | Cmd::ClipSet(..) => {}
    }
    Ok(())
}

// ------------------------------------------------------------ platform ---
#[cfg(windows)]
fn move_to(_e: &mut Enigo, x: i32, y: i32) -> Result<(), String> {
    // SetCursorPos understands the whole virtual desktop (all monitors).
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y) };
    Ok(())
}

// enigo's macOS moves carry the movement reversed (and none at an edge), so the hidden Dock
// never appears: send the move ourselves.
#[cfg(target_os = "macos")]
fn move_to(e: &mut Enigo, x: i32, y: i32) -> Result<(), String> {
    if crate::macos::move_mouse(x, y) {
        return Ok(());
    }
    e.move_mouse(x, y, enigo::Coordinate::Abs).map_err(|x| x.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn move_to(e: &mut Enigo, x: i32, y: i32) -> Result<(), String> {
    e.move_mouse(x, y, enigo::Coordinate::Abs).map_err(|x| x.to_string())
}

/// How far a pointer on a screen edge is pushed against it (Linux): a hidden dock (the
/// Ubuntu dock, GNOME's hot corner…) opens on pressure against the edge, not on a pointer
/// that only lands on it.
#[cfg(target_os = "linux")]
pub const EDGE_PUSH: i32 = 8;

#[cfg(windows)]
fn location(_e: Option<&Enigo>) -> Option<(i32, i32)> {
    let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    let ok = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) };
    (ok != 0).then_some((p.x, p.y))
}

#[cfg(not(windows))]
fn location(e: Option<&Enigo>) -> Option<(i32, i32)> {
    e?.location().ok()
}


/// Browser `KeyboardEvent.code` -> key on the host. Keys are mapped by their
/// physical position so the host's own layout and modifiers decide the char.
#[cfg(windows)]
fn resolve(code: &str, key: &str) -> Option<Key> {
    let vk: u32 = match code {
        c if c.len() == 4 && c.starts_with("Key") => c.as_bytes()[3] as u32, // 'A'..'Z'
        c if c.len() == 6 && c.starts_with("Digit") => c.as_bytes()[5] as u32, // '0'..'9'
        c if c.len() == 7 && c.starts_with("Numpad") && c.as_bytes()[6].is_ascii_digit() => 0x60 + (c.as_bytes()[6] - b'0') as u32,
        c if c.starts_with('F') && c[1..].parse::<u32>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => 0x6F + c[1..].parse::<u32>().unwrap(),
        "Backspace" => 0x08, "Tab" => 0x09, "Enter" | "NumpadEnter" => 0x0D,
        "ShiftLeft" => 0xA0, "ShiftRight" => 0xA1, "ControlLeft" => 0xA2, "ControlRight" => 0xA3,
        "AltLeft" => 0xA4, "AltRight" => 0xA5, "Pause" => 0x13, "CapsLock" => 0x14, "Escape" => 0x1B,
        "Space" => 0x20, "PageUp" => 0x21, "PageDown" => 0x22, "End" => 0x23, "Home" => 0x24,
        "ArrowLeft" => 0x25, "ArrowUp" => 0x26, "ArrowRight" => 0x27, "ArrowDown" => 0x28,
        "PrintScreen" => 0x2C, "Insert" => 0x2D, "Delete" => 0x2E,
        "MetaLeft" | "OSLeft" => 0x5B, "MetaRight" | "OSRight" => 0x5C, "ContextMenu" => 0x5D,
        "NumpadMultiply" => 0x6A, "NumpadAdd" => 0x6B, "NumpadSubtract" => 0x6D, "NumpadDecimal" => 0x6E,
        "NumpadDivide" => 0x6F, "NumLock" => 0x90, "ScrollLock" => 0x91,
        "AudioVolumeMute" => 0xAD, "AudioVolumeDown" => 0xAE, "AudioVolumeUp" => 0xAF,
        "MediaTrackNext" => 0xB0, "MediaTrackPrevious" => 0xB1, "MediaPlayPause" => 0xB3,
        "Semicolon" => 0xBA, "Equal" => 0xBB, "Comma" => 0xBC, "Minus" => 0xBD, "Period" => 0xBE,
        "Slash" => 0xBF, "Backquote" => 0xC0, "BracketLeft" => 0xDB, "Backslash" => 0xDC,
        "BracketRight" => 0xDD, "Quote" => 0xDE, "IntlBackslash" => 0xE2,
        _ => {
            let mut ch = key.chars();
            return match (ch.next(), ch.next()) {
                (Some(c), None) => Some(Key::Unicode(c)),
                _ => None,
            };
        }
    };
    Some(Key::Other(vk))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn resolve(code: &str, key: &str) -> Option<Key> {
    // X11 keysyms
    let ks: u32 = match code {
        c if c.len() == 4 && c.starts_with("Key") => c.as_bytes()[3].to_ascii_lowercase() as u32,
        c if c.len() == 6 && c.starts_with("Digit") => c.as_bytes()[5] as u32,
        c if c.len() == 7 && c.starts_with("Numpad") && c.as_bytes()[6].is_ascii_digit() => 0xFFB0 + (c.as_bytes()[6] - b'0') as u32,
        c if c.starts_with('F') && c[1..].parse::<u32>().map(|n| (1..=24).contains(&n)).unwrap_or(false) => 0xFFBD + c[1..].parse::<u32>().unwrap(),
        "Backspace" => 0xFF08, "Tab" => 0xFF09, "Enter" => 0xFF0D, "NumpadEnter" => 0xFF8D,
        "Pause" => 0xFF13, "ScrollLock" => 0xFF14, "Escape" => 0xFF1B, "Home" => 0xFF50,
        "ArrowLeft" => 0xFF51, "ArrowUp" => 0xFF52, "ArrowRight" => 0xFF53, "ArrowDown" => 0xFF54,
        "PageUp" => 0xFF55, "PageDown" => 0xFF56, "End" => 0xFF57, "PrintScreen" => 0xFF61,
        "Insert" => 0xFF63, "ContextMenu" => 0xFF67, "NumLock" => 0xFF7F, "Delete" => 0xFFFF,
        "NumpadMultiply" => 0xFFAA, "NumpadAdd" => 0xFFAB, "NumpadSubtract" => 0xFFAD,
        "NumpadDecimal" => 0xFFAE, "NumpadDivide" => 0xFFAF,
        "ShiftLeft" => 0xFFE1, "ShiftRight" => 0xFFE2, "ControlLeft" => 0xFFE3, "ControlRight" => 0xFFE4,
        "CapsLock" => 0xFFE5, "AltLeft" => 0xFFE9, "AltRight" => 0xFFEA,
        "MetaLeft" | "OSLeft" => 0xFFEB, "MetaRight" | "OSRight" => 0xFFEC,
        "AudioVolumeDown" => 0x1008FF11, "AudioVolumeMute" => 0x1008FF12, "AudioVolumeUp" => 0x1008FF13,
        "MediaPlayPause" => 0x1008FF14, "MediaTrackPrevious" => 0x1008FF16, "MediaTrackNext" => 0x1008FF17,
        "Space" => 0x20, "Minus" => '-' as u32, "Equal" => '=' as u32, "BracketLeft" => '[' as u32,
        "BracketRight" => ']' as u32, "Backslash" | "IntlBackslash" => '\\' as u32, "Semicolon" => ';' as u32,
        "Quote" => '\'' as u32, "Comma" => ',' as u32, "Period" => '.' as u32, "Slash" => '/' as u32,
        "Backquote" => '`' as u32,
        _ => {
            let mut ch = key.chars();
            return match (ch.next(), ch.next()) {
                (Some(c), None) => Some(Key::Unicode(c)),
                _ => None,
            };
        }
    };
    Some(Key::Other(ks))
}

/// macOS: browser `KeyboardEvent.code` -> virtual key code (kVK_*). These are physical
/// positions too, so the Mac's own keyboard layout decides which character is typed.
/// Browser Ctrl / Alt / Meta map to Control / Option / Command.
#[cfg(target_os = "macos")]
fn resolve(code: &str, key: &str) -> Option<Key> {
    const LETTERS: [u32; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, // A..M
        0x2D, 0x1F, 0x23, 0x0C, 0x0F, 0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06, // N..Z
    ];
    const DIGITS: [u32; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const KEYPAD: [u32; 10] = [0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5B, 0x5C];
    const FKEYS: [u32; 20] = [
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, // F1..F10
        0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F, 0x50, 0x5A, // F11..F20
    ];
    let b = code.as_bytes();
    let vk: u32 = match code {
        c if c.len() == 4 && c.starts_with("Key") && b[3].is_ascii_uppercase() => LETTERS[(b[3] - b'A') as usize],
        c if c.len() == 6 && c.starts_with("Digit") && b[5].is_ascii_digit() => DIGITS[(b[5] - b'0') as usize],
        c if c.len() == 7 && c.starts_with("Numpad") && b[6].is_ascii_digit() => KEYPAD[(b[6] - b'0') as usize],
        c if c.starts_with('F') && c[1..].parse::<usize>().map(|n| (1..=20).contains(&n)).unwrap_or(false) => {
            FKEYS[c[1..].parse::<usize>().unwrap() - 1]
        }
        // media keys are special system events on macOS; enigo knows how to send them
        "AudioVolumeUp" => return Some(Key::VolumeUp),
        "AudioVolumeDown" => return Some(Key::VolumeDown),
        "AudioVolumeMute" => return Some(Key::VolumeMute),
        "MediaPlayPause" => return Some(Key::MediaPlayPause),
        "MediaTrackNext" => return Some(Key::MediaNextTrack),
        "MediaTrackPrevious" => return Some(Key::MediaPrevTrack),
        "Enter" => 0x24, "NumpadEnter" => 0x4C, "Tab" => 0x30, "Space" => 0x31,
        "Backspace" => 0x33, "Delete" => 0x75, "Escape" => 0x35, "Insert" => 0x72, // Help
        "ShiftLeft" => 0x38, "ShiftRight" => 0x3C, "ControlLeft" => 0x3B, "ControlRight" => 0x3E,
        "AltLeft" => 0x3A, "AltRight" => 0x3D, "MetaLeft" | "OSLeft" => 0x37, "MetaRight" | "OSRight" => 0x36,
        "CapsLock" => 0x39, "ContextMenu" => 0x6E, "NumLock" => 0x47, // Clear
        "Home" => 0x73, "End" => 0x77, "PageUp" => 0x74, "PageDown" => 0x79,
        "ArrowLeft" => 0x7B, "ArrowRight" => 0x7C, "ArrowDown" => 0x7D, "ArrowUp" => 0x7E,
        "NumpadMultiply" => 0x43, "NumpadAdd" => 0x45, "NumpadSubtract" => 0x4E,
        "NumpadDecimal" => 0x41, "NumpadDivide" => 0x4B, "NumpadEqual" => 0x51,
        "Minus" => 0x1B, "Equal" => 0x18, "BracketLeft" => 0x21, "BracketRight" => 0x1E,
        "Backslash" => 0x2A, "Semicolon" => 0x29, "Quote" => 0x27, "Comma" => 0x2B,
        "Period" => 0x2F, "Slash" => 0x2C, "Backquote" => 0x32, "IntlBackslash" => 0x0A,
        "PrintScreen" | "ScrollLock" | "Pause" => return None,
        _ => {
            let mut ch = key.chars();
            return match (ch.next(), ch.next()) {
                (Some(c), None) => Some(Key::Unicode(c)),
                _ => None,
            };
        }
    };
    Some(Key::Other(vk))
}
