//! Persistent agent settings: device ID, password, relay address.
#![cfg_attr(not(feature = "agent"), allow(dead_code))]
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    pub id: String,
    pub token: String,
    pub salt: String,
    pub password: String,
    #[serde(default = "default_name")]
    pub name: String,
    /// Empty = run the built-in relay on `port`.
    #[serde(default)]
    pub relay: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "yes")]
    pub allow_control: bool,
    /// Viewers may read and write this computer's clipboard (copy / paste between the two).
    #[serde(default = "yes")]
    pub clipboard: bool,
    /// Viewers hear what this computer plays (never the microphone).
    #[serde(default)]
    pub sound: bool,
    /// Viewers may speak through this computer's speakers. Its own microphone is never a setting:
    /// it is turned on in the window, each time.
    #[serde(default = "yes")]
    pub voice: bool,
    /// Publish on a free Cloudflare address (quick tunnel, or a named tunnel when a token is set).
    #[serde(default)]
    pub tunnel: bool,
    /// Token of a free Cloudflare named tunnel (fixed address on your own domain).
    #[serde(default)]
    pub tunnel_token: String,
    /// The fixed address of that named tunnel, e.g. https://remote.example.com (shown in the window).
    #[serde(default)]
    pub public_url: String,
    /// Stop the computer from going to sleep while AccessNow is open.
    #[serde(default = "yes")]
    pub keep_awake: bool,
    /// With `keep_awake`: also keep the screen on when nobody is connected, so the computer
    /// doesn't lock itself and the next viewer doesn't land on a lock screen.
    #[serde(default = "yes")]
    pub screen_on: bool,
    /// The first-start setup screen has been completed.
    #[serde(default)]
    pub setup_done: bool,
    #[serde(skip)]
    pub path: PathBuf,
}

fn default_name() -> String {
    hostname()
}
fn default_port() -> u16 {
    8080
}
fn yes() -> bool {
    true
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(if cfg!(windows) { "AccessNow" } else { "accessnow" })
}

pub fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(mac_computer_name)
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "My computer".into())
}

/// macOS: the name shown in System Settings → General → About (e.g. "Anna's MacBook Air").
fn mac_computer_name() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = std::process::Command::new("/usr/sbin/scutil").args(["--get", "ComputerName"]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::fill(&mut b[..]);
    hex::encode(b)
}

/// Easy to read out loud: no 0/O, 1/l/I.
pub fn random_password() -> String {
    const ALPHA: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    (0..8)
        .map(|_| ALPHA[rand::random_range(0..ALPHA.len())] as char)
        .collect()
}

/// Key used by the HMAC challenge. Mirrored in web/app.js.
pub fn derive_key(salt: &str, password: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(salt.as_bytes());
    h.update(b":");
    h.update(password.as_bytes());
    h.finalize().into()
}

pub fn pretty_id(id: &str) -> String {
    id.as_bytes()
        .chunks(3)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Config {
    pub fn load(path: Option<PathBuf>) -> Config {
        let path = path.unwrap_or_else(|| config_dir().join("config.json"));
        let mut cfg: Config = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| Config {
                id: String::new(),
                token: String::new(),
                salt: String::new(),
                password: String::new(),
                name: hostname(),
                relay: String::new(),
                port: 8080,
                allow_control: true,
                clipboard: true,
                sound: false,
                voice: true,
                tunnel: false,
                tunnel_token: String::new(),
                public_url: String::new(),
                keep_awake: true,
                screen_on: true,
                setup_done: false,
                path: PathBuf::new(),
            });
        cfg.path = path;
        let mut changed = false;
        if cfg.id.len() < 6 {
            cfg.id = rand::random_range(100_000_000u32..1_000_000_000).to_string();
            changed = true;
        }
        if cfg.token.len() < 16 {
            cfg.token = random_hex(24);
            changed = true;
        }
        if cfg.salt.is_empty() {
            cfg.salt = random_hex(8);
            changed = true;
        }
        if cfg.password.is_empty() {
            cfg.password = random_password();
            changed = true;
        }
        if changed {
            cfg.save();
        }
        cfg
    }

    pub fn save(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("tmp");
        if let Ok(s) = serde_json::to_string_pretty(self) {
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
    }

    pub fn key(&self) -> [u8; 32] {
        derive_key(&self.salt, &self.password)
    }

    /// Leading / trailing spaces are dropped (the web viewer does the same with what is typed).
    pub fn set_password(&mut self, pw: &str) -> Result<(), String> {
        let pw = pw.trim();
        if pw.chars().count() < 4 {
            return Err("Password must be at least 4 characters".into());
        }
        self.password = pw.to_string();
        self.save();
        Ok(())
    }
}
