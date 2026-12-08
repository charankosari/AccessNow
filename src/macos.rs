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
