//! `accessnow --install`: copy the app to a per-user location, add a menu
//! entry and start it automatically at login (no admin rights needed).
//!
//! - Windows: %LOCALAPPDATA%\AccessNow + HKCU Run key + Start-menu shortcut
//! - macOS:   an AccessNow.app bundle (the one already in Applications, or
//!            ~/Applications/AccessNow.app) + a LaunchAgent in ~/Library/LaunchAgents
//! - Linux:   ~/.local/bin + XDG autostart and menu .desktop files
use std::path::PathBuf;

fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())
}

fn copy_self(dest: &PathBuf) -> Result<(), String> {
    let me = current_exe()?;
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let same = std::fs::canonicalize(&me).ok() == std::fs::canonicalize(dest).ok();
    if !same {
        std::fs::copy(&me, dest).map_err(|e| format!("copy to {}: {e}", dest.display()))?;
    }
    Ok(())
}

#[cfg(windows)]
fn dest() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("AccessNow").join("accessnow.exe")
}

/// Installed by the .deb package (or another system package): that copy is used as it is.
#[cfg(all(unix, not(target_os = "macos")))]
fn system_copy() -> Option<PathBuf> {
    let exe = std::fs::canonicalize(current_exe().ok()?).ok()?;
    (exe.starts_with("/usr/") || exe.starts_with("/opt/")).then_some(exe)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn dest() -> PathBuf {
    system_copy().unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".local/bin/accessnow"))
}

#[cfg(windows)]
pub fn install() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let exe = dest();
    copy_self(&exe)?;
    let run_value = format!("\"{}\" --minimized", exe.display());
    let st = Command::new("reg")
        .args(["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "AccessNow", "/t", "REG_SZ", "/d", &run_value, "/f"])
        .creation_flags(0x0800_0000)
        .output().map_err(|e| e.to_string())?;
    if !st.status.success() {
        return Err(format!("could not add autostart: {}", String::from_utf8_lossy(&st.stderr)));
    }
    // Start-menu shortcut
    let lnk = dirs::data_dir().unwrap_or_default().join(r"Microsoft\Windows\Start Menu\Programs\AccessNow.lnk");
    let ps = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Save()",
        lnk.display().to_string().replace('\'', "''"),
        exe.display().to_string().replace('\'', "''")
    );
    let _ = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ps]).creation_flags(0x0800_0000).output();
    Ok(format!("Installed to {}\nIt will start automatically when you log in (Start menu: AccessNow).", exe.display()))
}

#[cfg(windows)]
pub fn uninstall() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let _ = Command::new("reg")
        .args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "AccessNow", "/f"])
        .creation_flags(0x0800_0000)
        .output();
    let lnk = dirs::data_dir().unwrap_or_default().join(r"Microsoft\Windows\Start Menu\Programs\AccessNow.lnk");
    let _ = std::fs::remove_file(lnk);
    Ok(format!("Autostart and Start-menu entry removed. You can delete {} manually.", dest().display()))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn desktop_entry(exe: &std::path::Path, args: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=AccessNow\nComment=Remote access to this computer\nExec=\"{}\" {args}\nIcon=accessnow\nTerminal=false\nCategories=Network;RemoteAccess;\nStartupWMClass=accessnow\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn install() -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    let exe = dest();
    let packaged = system_copy().is_some();
    if !packaged {
        copy_self(&exe)?;
        let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
    }
    let cfg = dirs::config_dir().ok_or("no config dir")?;
    let data = dirs::data_dir().ok_or("no data dir")?;
    std::fs::create_dir_all(cfg.join("autostart")).map_err(|e| e.to_string())?;
    std::fs::write(cfg.join("autostart/accessnow.desktop"), desktop_entry(&exe, "--minimized")).map_err(|e| e.to_string())?;
    // the .deb package brings its own menu entry and icon
    if !packaged {
        let apps = data.join("applications");
        std::fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
        std::fs::write(apps.join("accessnow.desktop"), desktop_entry(&exe, "")).map_err(|e| e.to_string())?;
        let icons = data.join("icons/hicolor/512x512/apps");
        if std::fs::create_dir_all(&icons).is_ok() {
            let _ = std::fs::write(icons.join("accessnow.png"), ICON_PNG);
        }
    }
    Ok(format!("Installed to {}\nIt will start automatically when you log in (app menu: AccessNow).", exe.display()))
}

#[cfg(all(unix, not(target_os = "macos")))]
const ICON_PNG: &[u8] = include_bytes!("../web/icon-512.png");

#[cfg(all(unix, not(target_os = "macos")))]
pub fn uninstall() -> Result<String, String> {
    if let Some(c) = dirs::config_dir() {
        let _ = std::fs::remove_file(c.join("autostart/accessnow.desktop"));
    }
    if system_copy().is_some() {
        return Ok("Start at login removed. To remove the app itself: sudo apt remove accessnow".into());
    }
    if let Some(d) = dirs::data_dir() {
        let _ = std::fs::remove_file(d.join("applications/accessnow.desktop"));
        let _ = std::fs::remove_file(d.join("icons/hicolor/512x512/apps/accessnow.png"));
    }
    Ok(format!("Autostart and menu entry removed. You can delete {} manually.", dest().display()))
}

/// Is AccessNow set to start automatically at login?
#[cfg(windows)]
pub fn is_installed() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "AccessNow"])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn is_installed() -> bool {
    dirs::config_dir().is_some_and(|c| c.join("autostart/accessnow.desktop").is_file())
}

/// Is this process already the installed copy?
pub fn running_installed_copy() -> bool {
    match (current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok()), std::fs::canonicalize(dest()).ok()) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Start the installed copy (used right after `--install`).
pub fn launch_installed() {
    #[cfg(target_os = "macos")]
    if let Some(app) = macos::bundle_of(&dest()) {
        // through Launch Services, so macOS treats it as the app itself (permissions, Dock icon)
        let _ = std::process::Command::new("/usr/bin/open").arg(app).spawn();
        return;
    }
    let _ = std::process::Command::new(dest()).spawn();
}

/// Turn only "start at login" on or off (leaves the menu entry alone).
/// If the app is not installed yet, a full install is done first.
#[cfg(windows)]
pub fn set_autostart(on: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    if on {
        if !dest().is_file() {
            return install().map(|_| ());
        }
        let run_value = format!("\"{}\" --minimized", dest().display());
        let st = Command::new("reg")
            .args(["add", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "AccessNow", "/t", "REG_SZ", "/d", &run_value, "/f"])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| e.to_string())?;
        if !st.status.success() {
            return Err("could not turn on start with Windows".into());
        }
    } else {
        let _ = Command::new("reg")
            .args(["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "AccessNow", "/f"])
            .creation_flags(0x0800_0000)
            .output();
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_autostart(on: bool) -> Result<(), String> {
    if on {
        install().map(|_| ())
    } else {
        if let Some(c) = dirs::config_dir() {
            let _ = std::fs::remove_file(c.join("autostart/accessnow.desktop"));
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ macOS ---
#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};

    pub const AGENT_LABEL: &str = "com.accessnow.agent";
    const INFO_PLIST: &str = include_str!("../packaging/macos/Info.plist");

    /// `/…/AccessNow.app` for `/…/AccessNow.app/Contents/MacOS/accessnow`.
    pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
        let macos = exe.parent()?;
        let contents = macos.parent()?;
        let app = contents.parent()?;
        (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app")
            .then(|| app.to_path_buf())
    }

    /// The app bundle this process runs from, if any.
    pub fn running_bundle() -> Option<PathBuf> {
        let exe = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
        bundle_of(&exe)
    }

    /// Opened straight from the .dmg, or from Downloads (macOS then runs it from a
    /// temporary read-only copy): not a place to start from at every login.
    pub fn is_temporary(app: &Path) -> bool {
        let s = app.to_string_lossy();
        s.starts_with("/Volumes/") || s.contains("/AppTranslocation/")
    }

    pub fn launch_agent() -> Option<PathBuf> {
        Some(dirs::home_dir()?.join("Library/LaunchAgents").join(format!("{AGENT_LABEL}.plist")))
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    pub fn write_launch_agent(exe: &Path) -> Result<(), String> {
        let path = launch_agent().ok_or("no home folder")?;
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>--minimized</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#,
            xml_escape(&exe.display().to_string())
        );
        std::fs::write(&path, plist).map_err(|e| format!("write {}: {e}", path.display()))
    }

    /// Put a complete AccessNow.app at `app`: copy the running bundle, or wrap the bare
    /// binary into a new bundle. macOS keeps Screen Recording / Accessibility permissions
    /// per app, so a real bundle means they are asked for once and remembered.
    pub fn make_bundle(app: &Path) -> Result<(), String> {
        if let Some(src) = running_bundle() {
            if src != app {
                let _ = std::fs::remove_dir_all(app);
                let st = std::process::Command::new("/usr/bin/ditto").arg(&src).arg(app).status().map_err(|e| e.to_string())?;
                if !st.success() {
                    return Err(format!("could not copy the app to {}", app.display()));
                }
            }
            return Ok(());
        }
        use std::os::unix::fs::PermissionsExt;
        let exe = app.join("Contents/MacOS/accessnow");
        super::copy_self(&exe)?;
        let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
        let version = env!("CARGO_PKG_VERSION");
        std::fs::write(app.join("Contents/Info.plist"), INFO_PLIST.replace("0.0.0", version)).map_err(|e| e.to_string())?;
        // ad-hoc signature for the whole bundle, so macOS can recognise it again next time
        let _ = std::process::Command::new("/usr/bin/codesign").args(["--force", "--deep", "--sign", "-"]).arg(app).output();
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn dest() -> PathBuf {
    // Already in an app bundle (e.g. dragged to Applications from the .dmg): that is the
    // installed copy. Copying it elsewhere would make macOS ask for permissions again.
    if let Some(app) = macos::running_bundle().filter(|a| !macos::is_temporary(a)) {
        if let Ok(exe) = current_exe().and_then(|p| std::fs::canonicalize(p).map_err(|e| e.to_string())) {
            if let Some(name) = exe.file_name() {
                return app.join("Contents/MacOS").join(name);
            }
        }
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("Applications/AccessNow.app/Contents/MacOS/accessnow")
}

#[cfg(target_os = "macos")]
pub fn install() -> Result<String, String> {
    let exe = dest();
    let app = macos::bundle_of(&exe).ok_or("unexpected install location")?;
    macos::make_bundle(&app)?;
    macos::write_launch_agent(&exe)?;
    Ok(format!("Installed: {}\nIt will open automatically when you log in.", app.display()))
}

#[cfg(target_os = "macos")]
pub fn uninstall() -> Result<String, String> {
    if let Some(p) = macos::launch_agent() {
        let _ = std::fs::remove_file(p);
    }
    let app = macos::bundle_of(&dest()).unwrap_or_else(dest);
    Ok(format!("Start at login removed. To remove the app, move {} to the Bin.", app.display()))
}

#[cfg(target_os = "macos")]
pub fn is_installed() -> bool {
    macos::launch_agent().is_some_and(|p| p.is_file())
}

#[cfg(target_os = "macos")]
pub fn set_autostart(on: bool) -> Result<(), String> {
    if on {
        install().map(|_| ())
    } else {
        if let Some(p) = macos::launch_agent() {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }
}
