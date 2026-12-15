//! Keep the computer reachable: no sleep while AccessNow is open, screen kept on (so it
//! doesn't lock itself) all that time or, if chosen, only while someone is watching (Windows: SetThreadExecutionState, macOS: caffeinate,
//! Linux: systemd-inhibit + the desktop's screen saver inhibit), and (Windows, optional) keep working when the
//! laptop lid is closed on mains power.
use std::sync::{Arc, RwLock};
use std::time::Duration;

use crate::agent::Shared;
use crate::config::Config;

/// Background thread that holds the "stay awake" request for as long as the app runs.
/// The request disappears by itself when the process exits, so closing the app
/// gives the computer its normal sleep behaviour back.
pub fn spawn_keep_awake(cfg: Arc<RwLock<Config>>, ui: Shared) {
    std::thread::Builder::new()
        .name("keep-awake".into())
        .spawn(move || {
            let mut applied: Option<(bool, bool)> = None;
            #[cfg(unix)]
            let mut inhibit: Option<std::process::Child> = None;
            #[cfg(target_os = "macos")]
            let mut inhibit_screen = false;
            #[cfg(target_os = "linux")]
            let mut screen: Option<(ashpd::zbus::Connection, u32)> = None;
            loop {
                let (awake, screen_on) = {
                    let c = cfg.read().unwrap();
                    (c.keep_awake, c.screen_on)
                };
                let watching = !ui.lock().unwrap().sessions.is_empty();
                let want = (awake, awake && (screen_on || watching));
                if applied != Some(want) {
                    applied = Some(want);
                    #[cfg(windows)]
                    unsafe {
                        use windows_sys::Win32::System::Power::*;
                        let mut f = ES_CONTINUOUS;
                        if want.0 { f |= ES_SYSTEM_REQUIRED; }
                        if want.1 { f |= ES_DISPLAY_REQUIRED; }
                        SetThreadExecutionState(f);
                    }
                    // macOS: `caffeinate -w <pid>` ends together with this process. -i keeps the Mac
                    // from idle-sleeping, -d also keeps the screen on.
                    #[cfg(target_os = "macos")]
                    {
                        if inhibit.is_some() && (!want.0 || inhibit_screen != want.1) {
                            if let Some(mut c) = inhibit.take() {
                                let _ = c.kill();
                                let _ = c.wait();
                            }
                        }
                        if want.0 && inhibit.is_none() {
                            let flags = if want.1 { "-dis" } else { "-is" };
                            inhibit = std::process::Command::new("/usr/bin/caffeinate")
                                .args([flags, "-w", &std::process::id().to_string()])
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .spawn()
                                .ok();
                            inhibit_screen = want.1;
                        }
                    }
                    #[cfg(all(unix, not(target_os = "macos")))]
                    {
                        if want.0 && inhibit.is_none() {
                            // `tail --pid` ends together with this process, releasing the inhibitor.
                            inhibit = std::process::Command::new("systemd-inhibit")
                                .args(["--what=idle:sleep", "--who=AccessNow", "--why=Remote access is on", "--mode=block",
                                       "tail", "-f", "/dev/null", &format!("--pid={}", std::process::id())])
                                .stdout(std::process::Stdio::null())
                                .stderr(std::process::Stdio::null())
                                .spawn()
                                .ok();
                        } else if !want.0 {
                            if let Some(mut c) = inhibit.take() {
                                let _ = c.kill();
                                let _ = c.wait();
                            }
                        }
                    }
                    tracing::info!("keep awake: {} (screen on: {})", want.0, want.1);
                }
                // GNOME / KDE decide on screen blanking themselves (not through logind): ask the
                // desktop's screen saver to stay off. Outside the block above so that it is tried
                // again when the desktop isn't ready yet (started at login).
                #[cfg(target_os = "linux")]
                screen_inhibit(want.1, &mut screen);
                std::thread::sleep(Duration::from_secs(3));
            }
        })
        .ok();
}

/// Linux: org.freedesktop.ScreenSaver.Inhibit (GNOME, KDE Plasma, Xfce…). The desktop drops
/// the request by itself if AccessNow exits, so the screen can never stay on by mistake.
#[cfg(target_os = "linux")]
fn screen_inhibit(on: bool, held: &mut Option<(ashpd::zbus::Connection, u32)>) {
    use ashpd::zbus;
    const NAME: &str = "org.freedesktop.ScreenSaver";
    const PATH: &str = "/org/freedesktop/ScreenSaver";
    if on == held.is_some() {
        return;
    }
    if let Some((c, cookie)) = held.take() {
        let _ = pollster::block_on(c.call_method(Some(NAME), PATH, Some(NAME), "UnInhibit", &(cookie,)));
        return;
    }
    let r = pollster::block_on(async {
        let c = zbus::Connection::session().await?;
        let m = c.call_method(Some(NAME), PATH, Some(NAME), "Inhibit", &("AccessNow", "Remote access is on")).await?;
        let cookie: u32 = m.body().deserialize()?;
        Ok::<_, zbus::Error>((c, cookie))
    });
    match r {
        Ok(x) => *held = Some(x),
        Err(e) => tracing::debug!("could not keep the screen on: {e}"),
    }
}

// ------------------------------------------------ lid action (Windows) ---
#[cfg(windows)]
fn powercfg(args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powercfg")
        .args(args)
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// What closing the lid does on mains power: Some(0) = do nothing, 1 = sleep, 2 = hibernate, 3 = shut down.
#[cfg(windows)]
pub fn lid_action_ac() -> Option<u32> {
    let out = powercfg(&["/qh", "SCHEME_CURRENT", "SUB_BUTTONS", "LIDACTION"])?;
    // The first "0x…" value is the AC (plugged in) index, the second the DC (battery) one.
    let v = out.lines().find_map(|l| l.split("0x").nth(1).map(str::trim).map(str::to_owned))?;
    u32::from_str_radix(&v, 16).ok()
}

/// Set "when I close the lid" on mains power. Battery behaviour is left alone
/// so a laptop in a bag still goes to sleep.
#[cfg(windows)]
pub fn set_lid_action_ac(v: u32) -> Result<(), String> {
    powercfg(&["/setacvalueindex", "SCHEME_CURRENT", "SUB_BUTTONS", "LIDACTION", &v.to_string()])
        .ok_or("Windows refused to change the lid setting")?;
    powercfg(&["/setactive", "SCHEME_CURRENT"]).ok_or("Windows refused to apply the lid setting")?;
    Ok(())
}
