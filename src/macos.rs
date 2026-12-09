//! macOS privacy permissions. Without them the app runs but is not useful:
//! - Screen Recording: otherwise screenshots show only the wallpaper and menu bar
//! - Accessibility: otherwise mouse and keyboard from the viewer are ignored
//!
//! macOS remembers both per app, so they are asked for once (AccessNow.app).

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

/// May this app capture the screen? (macOS may only notice a new grant after a restart.)
pub fn screen_recording_allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Shows the system "allow screen recording" prompt once and adds AccessNow to the
/// list in System Settings, so the user only has to switch it on.
pub fn request_screen_recording() {
    if !screen_recording_allowed() {
        unsafe { CGRequestScreenCaptureAccess() };
    }
}

/// May this app send mouse and keyboard events?
pub fn accessibility_allowed() -> bool {
    unsafe { AXIsProcessTrusted() }
}

fn open_settings(pane: &str) {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg(format!("x-apple.systempreferences:com.apple.preference.security?{pane}"))
        .spawn();
}

pub fn open_screen_recording_settings() {
    open_settings("Privacy_ScreenCapture");
}

pub fn open_accessibility_settings() {
    open_settings("Privacy_Accessibility");
}

/// Quit and open the app again (a new Screen Recording grant needs a fresh start).
pub fn relaunch() -> ! {
    let exe = std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok());
    // `.app/Contents/MacOS/x` -> open the bundle through Launch Services; else start the binary
    let app = exe.as_ref().and_then(|e| e.ancestors().nth(3)).filter(|a| a.extension().is_some_and(|x| x == "app"));
    let cmd = match (app, &exe) {
        // -n: a new instance even though this one is still running (it exits right below)
        (Some(app), _) => std::process::Command::new("/usr/bin/open").arg("-n").arg(app).spawn(),
        (None, Some(exe)) => std::process::Command::new(exe).spawn(),
        (None, None) => std::process::exit(0),
    };
    let _ = cmd;
    std::process::exit(0);
}

// ------------------------------------------------------------ mouse moves ---
#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    w: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}
type CFRef = *mut std::ffi::c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreate(source: CFRef) -> CFRef;
    fn CGEventGetLocation(event: CFRef) -> CGPoint;
    fn CGEventCreateMouseEvent(source: CFRef, kind: u32, at: CGPoint, button: u32) -> CFRef;
    fn CGEventSetIntegerValueField(event: CFRef, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: CFRef);
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGGetDisplaysWithPoint(at: CGPoint, max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(r: CFRef);
}

/// Move the pointer the way a real mouse does: with the movement (delta) in the right
/// direction, and at a screen edge with a push against it. macOS needs that push to show a
/// hidden Dock (or the menu bar of a full-screen app): a pointer that only lands on the
/// edge is ignored. Returns false if the event could not be made.
pub fn move_mouse(x: i32, y: i32) -> bool {
    const MOVED: u32 = 5;
    const LEFT_DRAGGED: u32 = 6;
    const RIGHT_DRAGGED: u32 = 7;
    const OTHER_DRAGGED: u32 = 27;
    const DELTA_X: u32 = 4; // kCGMouseEventDeltaX
    const DELTA_Y: u32 = 5; // kCGMouseEventDeltaY
    const COMBINED_STATE: i32 = 0;
    const HID_TAP: u32 = 0;
    const PUSH: i64 = 6;
    unsafe {
        let now = CGEventCreate(std::ptr::null_mut());
        if now.is_null() {
            return false;
        }
        let here = CGEventGetLocation(now);
        CFRelease(now);
        let to = CGPoint { x: x as f64, y: y as f64 };
        let mut dx = (to.x - here.x).round() as i64;
        let mut dy = (to.y - here.y).round() as i64;
        let (mut id, mut n) = (0u32, 0u32);
        if CGGetDisplaysWithPoint(to, 1, &mut id, &mut n) == 0 && n == 1 {
            let b = CGDisplayBounds(id);
            if to.y >= b.origin.y + b.size.h - 1.0 {
                dy = dy.max(PUSH);
            } else if to.y <= b.origin.y {
                dy = dy.min(-PUSH);
            }
            if to.x >= b.origin.x + b.size.w - 1.0 {
                dx = dx.max(PUSH);
            } else if to.x <= b.origin.x {
                dx = dx.min(-PUSH);
            }
        }
        // a held button makes it a drag (selecting text, moving windows)
        let (kind, button) = if CGEventSourceButtonState(COMBINED_STATE, 0) {
            (LEFT_DRAGGED, 0)
        } else if CGEventSourceButtonState(COMBINED_STATE, 1) {
            (RIGHT_DRAGGED, 1)
        } else if CGEventSourceButtonState(COMBINED_STATE, 2) {
            (OTHER_DRAGGED, 2)
        } else {
            (MOVED, 0)
        };
        let ev = CGEventCreateMouseEvent(std::ptr::null_mut(), kind, to, button);
        if ev.is_null() {
            return false;
        }
        CGEventSetIntegerValueField(ev, DELTA_X, dx);
        CGEventSetIntegerValueField(ev, DELTA_Y, dy);
        CGEventPost(HID_TAP, ev);
        CFRelease(ev);
        true
    }
}
