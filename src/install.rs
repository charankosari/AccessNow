//! `accessnow --install`: copy the app to a per-user location, add a menu
//! entry and start it automatically at login (no admin rights needed).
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

#[cfg(not(windows))]
fn dest() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".local/bin/accessnow")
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

#[cfg(not(windows))]
fn desktop_entry(exe: &std::path::Path, args: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=AccessNow\nComment=Remote access to this computer\nExec=\"{}\" {args}\nIcon=preferences-desktop-remote-desktop\nTerminal=false\nCategories=Network;RemoteAccess;\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    )
}

#[cfg(not(windows))]
pub fn install() -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    let exe = dest();
    copy_self(&exe)?;
    let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
    let cfg = dirs::config_dir().ok_or("no config dir")?;
    let apps = dirs::data_dir().ok_or("no data dir")?.join("applications");
    std::fs::create_dir_all(cfg.join("autostart")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&apps).map_err(|e| e.to_string())?;
    std::fs::write(cfg.join("autostart/accessnow.desktop"), desktop_entry(&exe, "--minimized")).map_err(|e| e.to_string())?;
    std::fs::write(apps.join("accessnow.desktop"), desktop_entry(&exe, "")).map_err(|e| e.to_string())?;
    Ok(format!("Installed to {}\nIt will start automatically when you log in (app menu: AccessNow).", exe.display()))
}

#[cfg(not(windows))]
pub fn uninstall() -> Result<String, String> {
    if let Some(c) = dirs::config_dir() {
        let _ = std::fs::remove_file(c.join("autostart/accessnow.desktop"));
    }
    if let Some(d) = dirs::data_dir() {
        let _ = std::fs::remove_file(d.join("applications/accessnow.desktop"));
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

#[cfg(not(windows))]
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

/// Path of the installed copy.
pub fn installed_exe() -> PathBuf {
    dest()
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

#[cfg(not(windows))]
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
