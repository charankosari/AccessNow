//! Host agent: keeps a connection to the relay, authenticates viewers,
//! streams the screen and applies their mouse / keyboard input.
use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, oneshot, Notify};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{info, warn};

use crate::capture::{list_monitors, Capturer, Geom};
use crate::config::{Config, VERSION};
use crate::input::{Cmd, InputHandle};
use crate::voice::{Player, Voice};

const MAX_INFLIGHT: usize = 3;
const NO_VOICE: &str = "Voice calls are turned off on that computer";

#[derive(Default, Clone)]
pub struct UiState {
    pub status: String,
    pub detail: String,
    pub lan: Vec<String>,
    pub public_url: Option<String>,
    /// internet sharing: "off", "starting", "on", "error"
    pub tunnel: String,
    pub relay_url: String,
    pub sessions: Vec<(u64, String, Instant)>,
    /// why the sound can't be recorded, if it can't
    pub sound_error: Option<String>,
    /// why this computer's microphone does not work, if it is on but doesn't
    pub mic_error: Option<String>,
    /// sessions whose microphone is on: they are heard here
    pub talking: Vec<u64>,
}

pub type Shared = Arc<Mutex<UiState>>;

struct AuthGuard {
    failures: u32,
    locked_until: Option<Instant>,
    /// The key the failures were counted against: a new password starts with a clean slate.
    key: [u8; 32],
}

pub struct Ctx {
    pub cfg: Arc<RwLock<Config>>,
    pub input: InputHandle,
    pub ui: Shared,
    /// Disconnects every viewer; the text is shown to them.
    pub kill: broadcast::Sender<&'static str>,
    pub voice: Arc<Voice>,
    relay: String,
    relay_key: String,
    guard: Mutex<AuthGuard>,
    next_session: Mutex<u64>,
}

pub fn os_label() -> String {
    if cfg!(windows) { "Windows".into() } else if cfg!(target_os = "macos") { "macOS".into() } else { "Linux".into() }
}

fn to_ws(url: &str) -> String {
    let u = url.trim_end_matches('/');
    if let Some(r) = u.strip_prefix("https://") {
        format!("wss://{r}")
    } else if let Some(r) = u.strip_prefix("http://") {
        format!("ws://{r}")
    } else if u.starts_with("ws://") || u.starts_with("wss://") {
        u.to_string()
    } else {
        format!("wss://{u}")
    }
}

fn set_status(ui: &Shared, s: &str, detail: &str) {
    let mut u = ui.lock().unwrap();
    u.status = s.into();
    u.detail = detail.into();
}

fn text(v: Value) -> Message {
    Message::Text(v.to_string().into())
}

impl Ctx {
    pub fn new(cfg: Arc<RwLock<Config>>, input: InputHandle, ui: Shared, relay: String, relay_key: String) -> Arc<Ctx> {
        let (kill, _) = broadcast::channel(4);
        ui.lock().unwrap().relay_url = relay.clone();
        let voice = Voice::new(ui.clone());
        Arc::new(Ctx {
            cfg, input, ui, kill, voice, relay, relay_key,
            guard: Mutex::new(AuthGuard { failures: 0, locked_until: None, key: [0; 32] }),
            next_session: Mutex::new(0),
        })
    }

    fn allow_control(&self) -> bool {
        self.cfg.read().unwrap().allow_control
    }

    fn share_clipboard(&self) -> bool {
        self.cfg.read().unwrap().clipboard
    }
}

/// Main loop: stay registered with the relay, open a data socket per viewer.
pub async fn run(ctx: Arc<Ctx>) {
    let mut backoff = 1u64;
    loop {
        set_status(&ctx.ui, "connecting", &ctx.relay);
        match control_loop(&ctx, &mut backoff).await {
            Ok(()) => {}
            Err(e) => info!("relay connection: {e}"),
        }
        set_status(&ctx.ui, "offline", &format!("Reconnecting to {} …", ctx.relay));
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(20);
    }
}

async fn control_loop(ctx: &Arc<Ctx>, backoff: &mut u64) -> Result<(), String> {
    let url = format!("{}/ws/agent", to_ws(&ctx.relay));
    let (ws, _) = connect_async(&url).await.map_err(|e| e.to_string())?;
    let (mut sink, mut stream) = ws.split();
    let reg = {
        let c = ctx.cfg.read().unwrap();
        json!({"type":"register","id":c.id,"token":c.token,"name":c.name,"os":os_label(),
               "relay_key":ctx.relay_key,"version":VERSION})
    };
    sink.send(text(reg)).await.map_err(|e| e.to_string())?;
    let reply = tokio::time::timeout(Duration::from_secs(15), stream.next()).await
        .map_err(|_| "relay did not answer".to_string())?;
    let reply: Value = match reply {
        Some(Ok(Message::Text(t))) => serde_json::from_str(t.as_str()).unwrap_or_default(),
        _ => return Err("relay closed the connection".into()),
    };
    if reply["type"] != "registered" {
        let err = reply["error"].as_str().unwrap_or("rejected");
        let msg = match err {
            "id_taken" => "This ID is already in use on the relay (another copy running?)",
            "bad_relay_key" => "The relay rejected the relay key",
            other => other,
        };
        set_status(&ctx.ui, "error", msg);
        tokio::time::sleep(Duration::from_secs(15)).await;
        return Err(msg.to_string());
    }
    *backoff = 1;
    set_status(&ctx.ui, "online", &ctx.relay);
    info!("online at {} – ready for viewers", ctx.relay);
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    loop {
        tokio::select! {
            msg = stream.next() => match msg {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                    if v["type"] == "session" {
                        let ctx = ctx.clone();
                        tokio::spawn(async move {
                            if let Err(e) = session(ctx, v).await { info!("session ended: {e}"); }
                        });
                    }
                }
                Some(Ok(_)) => {}
                _ => return Err("disconnected".into()),
            },
            _ = ping.tick() => {
                sink.send(Message::Ping(Vec::new().into())).await.map_err(|e| e.to_string())?;
            }
        }
    }
}

// ------------------------------------------------------------ sessions ---
enum CapReq {
    Frame(oneshot::Sender<(Result<Option<Vec<u8>>, String>, Geom)>),
    Monitor(usize),
    Preset(String, Option<u32>),
    Full,
}

fn spawn_capturer() -> std::sync::mpsc::Sender<CapReq> {
    let (tx, rx) = std::sync::mpsc::channel::<CapReq>();
    std::thread::Builder::new().name("capture".into()).spawn(move || {
        let mut cap = Capturer::new();
        while let Ok(req) = rx.recv() {
            match req {
                CapReq::Frame(reply) => {
                    let r = cap.capture();
                    let _ = reply.send((r, cap.geom));
                }
                CapReq::Monitor(i) => cap.set_monitor(i),
                CapReq::Preset(p, w) => cap.set_preset(&p, w),
                CapReq::Full => cap.request_full(),
            }
        }
    }).expect("capture thread");
    tx
}

async fn session(ctx: Arc<Ctx>, info: Value) -> Result<(), String> {
    let sid = info["sid"].as_str().unwrap_or("").to_string();
    let ip = info["ip"].as_str().unwrap_or("?").to_string();
    let token = ctx.cfg.read().unwrap().token.clone();
    let url = format!("{}/ws/session?sid={sid}&token={token}", to_ws(&ctx.relay));
    let (ws, _) = connect_async(&url).await.map_err(|e| e.to_string())?;
    let (mut sink, mut stream) = ws.split();

    // ---- authenticate (HMAC challenge, password never crosses the wire)
    let mut authed = false;
    for _ in 0..3 {
        let nonce = crate::config::random_hex(16);
        let (salt, name, key) = {
            let c = ctx.cfg.read().unwrap();
            (c.salt.clone(), c.name.clone(), c.key())
        };
        sink.send(text(json!({"type":"hello","salt":salt,"nonce":nonce,"name":name,
                              "os":os_label(),"version":VERSION}))).await.map_err(|e| e.to_string())?;
        let msg = tokio::time::timeout(Duration::from_secs(120), stream.next()).await
            .map_err(|_| "auth timeout".to_string())?;
        let v: Value = match msg {
            Some(Ok(Message::Text(t))) => serde_json::from_str(t.as_str()).unwrap_or_default(),
            _ => return Err("viewer left".into()),
        };
        if v["type"] != "auth" {
            return Err("unexpected message".into());
        }
        let locked = {
            let mut g = ctx.guard.lock().unwrap();
            if g.key != key {
                // the password was changed since the last failures: forget them
                *g = AuthGuard { failures: 0, locked_until: None, key };
            }
            g.locked_until.map(|t| t.saturating_duration_since(Instant::now()).as_secs()).filter(|s| *s > 0)
        };
        if let Some(secs) = locked {
            sink.send(text(json!({"type":"auth_fail","reason":"locked","retry":secs}))).await.ok();
            continue;
        }
        let given = hex::decode(v["hmac"].as_str().unwrap_or("")).unwrap_or_default();
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&key).expect("hmac key");
        mac.update(nonce.as_bytes());
        if mac.verify_slice(&given).is_ok() {
            ctx.guard.lock().unwrap().failures = 0;
            authed = true;
            break;
        }
        {
            let mut g = ctx.guard.lock().unwrap();
            g.failures += 1;
            warn!("wrong password from {ip} ({} failures)", g.failures);
            if g.failures >= 5 {
                let secs = 30u64 << (g.failures - 5).min(6);
                g.locked_until = Some(Instant::now() + Duration::from_secs(secs));
            }
        }
        sink.send(text(json!({"type":"auth_fail","reason":"password"}))).await.ok();
    }
    if !authed {
        return Err("authentication failed".into());
    }
    info!("viewer {ip} connected");

    let my_id = {
        let mut n = ctx.next_session.lock().unwrap();
        *n += 1;
        *n
    };
    ctx.ui.lock().unwrap().sessions.push((my_id, ip.clone(), Instant::now()));

    // ---- writer task: everything to the viewer goes through one channel
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(32);
    let writer = tokio::spawn(async move {
        while let Some(m) = out_rx.recv().await {
            if sink.send(m).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let cap = spawn_capturer();
    let inflight = Arc::new(Mutex::new(0usize));
    let acked = Arc::new(Notify::new());
    let wake = Arc::new(Notify::new());
    let geom = Arc::new(Mutex::new(Geom::default()));

    let monitors = tokio::task::spawn_blocking(list_monitors).await.unwrap_or_default();
    let primary = crate::capture::primary_index();
    let ok = json!({"type":"ok","monitors":monitors,"monitor":primary,"control":ctx.allow_control(),
                    "name":ctx.cfg.read().unwrap().name,"os":os_label(),
                    "cursorInFrame":crate::capture::cursor_in_frame(),
                    "sound":ctx.cfg.read().unwrap().sound,"voice":crate::voice::SUPPORTED});
    out_tx.send(text(ok)).await.ok();
    ctx.voice.join(my_id, out_tx.clone());

    let streamer = {
        let (cap, out_tx, inflight, acked, wake, geom, input, cfg) =
            (cap.clone(), out_tx.clone(), inflight.clone(), acked.clone(), wake.clone(), geom.clone(), ctx.input.clone(), ctx.cfg.clone());
        tokio::spawn(async move {
            let mut last_cursor: Option<Option<(f64, f64)>> = None;
            let mut last_control = cfg.read().unwrap().allow_control;
            let mut last_frame = Instant::now();
            let mut last_err: Option<String> = None;
            let mut last_in_frame = crate::capture::cursor_in_frame();
            let fps = 30u64;
            loop {
                let t0 = Instant::now();
                if *inflight.lock().unwrap() >= MAX_INFLIGHT {
                    if tokio::time::timeout(Duration::from_secs(3), acked.notified()).await.is_err() {
                        *inflight.lock().unwrap() = 0; // lost acks: never stall forever
                    }
                    continue;
                }
                let (tx, rx) = oneshot::channel();
                if cap.send(CapReq::Frame(tx)).is_err() {
                    break;
                }
                let Ok((res, g)) = rx.await else { break };
                *geom.lock().unwrap() = g;
                match res {
                    Ok(Some(frame)) => {
                        *inflight.lock().unwrap() += 1;
                        if out_tx.send(Message::Binary(frame.into())).await.is_err() {
                            break;
                        }
                        last_frame = Instant::now();
                    }
                    Ok(None) => {}
                    Err(e) => {
                        // say it once (e.g. Linux Wayland: "waiting for screen sharing to be allowed")
                        if last_err.as_deref() != Some(e.as_str()) {
                            warn!("capture: {e}");
                            let m = json!({"type":"info","message":format!("Screen: {e}")});
                            if out_tx.send(text(m)).await.is_err() {
                                break;
                            }
                            last_err = Some(e);
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        continue;
                    }
                }
                last_err = None;
                let cur = input.cursor(&g);
                if last_cursor != Some(cur) {
                    last_cursor = Some(cur);
                    let m = match cur {
                        Some((x, y)) => json!({"type":"cursor","x":x,"y":y}),
                        None => json!({"type":"cursor","hidden":true}),
                    };
                    if out_tx.send(text(m)).await.is_err() {
                        break;
                    }
                }
                // Linux Wayland: the pointer may start being drawn into the picture once sharing is allowed
                let in_frame = crate::capture::cursor_in_frame();
                if in_frame != last_in_frame {
                    last_in_frame = in_frame;
                    if out_tx.send(text(json!({"type":"cursorInFrame","on":in_frame}))).await.is_err() {
                        break;
                    }
                }
                // tell the viewer at once when the owner switches remote control on/off
                let control = cfg.read().unwrap().allow_control;
                if control != last_control {
                    last_control = control;
                    if out_tx.send(text(json!({"type":"control","on":control}))).await.is_err() {
                        break;
                    }
                }
                let idle = last_frame.elapsed() > Duration::from_secs(2);
                let interval = Duration::from_millis(if idle { 100 } else { 1000 / fps });
                let spent = t0.elapsed();
                if spent < interval {
                    let _ = tokio::time::timeout(interval - spent, wake.notified()).await;
                }
            }
        })
    };

    // ---- clipboard sync: send this computer's clipboard to the viewer whenever it changes
    // (e.g. after Ctrl+C on the remote screen). Only once the viewer asks for it.
    let clip_sync = Arc::new(AtomicBool::new(false));
    // hash of the text both sides already have, so nothing is echoed back
    let clip_known = Arc::new(Mutex::new(None::<u64>));
    let clip_watch = {
        let (sync, known, input, cfg, out_tx) = (clip_sync.clone(), clip_known.clone(), ctx.input.clone(), ctx.cfg.clone(), out_tx.clone());
        tokio::spawn(async move {
            let mut last_seq: Option<u32> = None;
            let mut primed = false;
            loop {
                tokio::time::sleep(Duration::from_millis(600)).await;
                if !sync.load(Ordering::Relaxed) || !cfg.read().unwrap().clipboard {
                    primed = false;
                    continue;
                }
                let seq = crate::input::clip_seq();
                if primed && seq.is_some() && seq == last_seq {
                    continue;
                }
                let (tx, rx) = oneshot::channel();
                input.send(Cmd::ClipGet(tx));
                let s = match rx.await {
                    Ok(Ok(s)) => s,
                    // Empty, or a picture: that is known now, so the next text copied is a new one.
                    Ok(Err(e)) if e == crate::input::CLIP_NO_TEXT => {
                        last_seq = seq;
                        primed = true;
                        continue;
                    }
                    // in use by another program: try again
                    _ => continue,
                };
                last_seq = seq;
                let h = hash_text(&s);
                let changed = {
                    let mut k = known.lock().unwrap();
                    let changed = *k != Some(h);
                    *k = Some(h);
                    changed
                };
                // the first read only learns what is there: don't overwrite the viewer's clipboard on connect
                if changed && primed && !s.is_empty() {
                    let m = json!({"type":"clip","auto":true,"text":s.chars().take(200_000).collect::<String>()});
                    if out_tx.send(text(m)).await.is_err() {
                        break;
                    }
                }
                primed = true;
            }
        })
    };

    // ---- sound: recorded while it is shared here and the viewer wants to hear it
    let sound_wanted = Arc::new(AtomicBool::new(false));
    // A viewer on this same computer would be recorded again and again: a loud echo.
    let here = ip.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback())
        || ctx.ui.lock().unwrap().lan.iter().any(|u| u.contains(&format!("//{ip}:")));
    let sound_watch = {
        let voice = ctx.voice.clone();
        let (wanted, ui, cfg, out_tx) = (sound_wanted.clone(), ctx.ui.clone(), ctx.cfg.clone(), out_tx.clone());
        tokio::spawn(async move {
            let mut last_on = None;
            let mut last_mic = false;
            let mut last_blocked = crate::input::ADMIN_BLOCKED.load(Ordering::Relaxed);
            let mut blocked_told: Option<Instant> = None;
            let mut told = false;
            let mut recording: Option<crate::audio::Capture> = None;
            loop {
                let on = cfg.read().unwrap().sound;
                if last_on.replace(on).is_some_and(|last| last != on)
                    && out_tx.send(text(json!({"type":"sound","on":on}))).await.is_err()
                {
                    break;
                }
                let blocked = crate::input::ADMIN_BLOCKED.load(Ordering::Relaxed);
                if blocked != std::mem::replace(&mut last_blocked, blocked)
                    && blocked_told.is_none_or(|t| t.elapsed() > Duration::from_secs(5))
                {
                    blocked_told = Some(Instant::now());
                    let m = "Windows doesn't let AccessNow control administrator windows (like Task Manager). Everything else works: click outside it, or press Keys → Show desktop";
                    out_tx.send(text(json!({"type":"info","message":m,"ms":7000}))).await.ok();
                }
                // the person at this computer turned their microphone on or off
                let mic = voice.mic_on();
                if mic != std::mem::replace(&mut last_mic, mic)
                    && out_tx.send(text(json!({"type":"voice","on":mic}))).await.is_err()
                {
                    break;
                }
                let want = on && wanted.load(Ordering::Relaxed);
                if want && here {
                    if !told {
                        told = true;
                        let m = "No sound here: this is the same computer, it would echo";
                        out_tx.send(text(json!({"type":"info","message":m}))).await.ok();
                    }
                } else if want && recording.is_none() {
                    recording = Some(crate::audio::start(out_tx.clone(), ui.clone()));
                } else if !want {
                    recording = None;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        })
    };

    // ---- input / commands from the viewer
    let mut kill = ctx.kill.subscribe();
    let input = ctx.input.clone();
    let mut player: Option<Player> = None; // while the viewer's microphone is on
    loop {
        let msg = tokio::select! {
            m = stream.next() => m,
            reason = kill.recv() => {
                if let Ok(reason) = reason {
                    out_tx.send(text(json!({"type":"bye","message":reason}))).await.ok();
                }
                break;
            }
        };
        let v: Value = match msg {
            Some(Ok(Message::Text(t))) => match serde_json::from_str(t.as_str()) { Ok(v) => v, Err(_) => continue },
            Some(Ok(Message::Binary(b))) => {
                if player.is_some() && !ctx.cfg.read().unwrap().voice {
                    player = None;
                    ctx.ui.lock().unwrap().talking.retain(|s| *s != my_id);
                    out_tx.send(text(json!({"type":"mic","on":false,"message":NO_VOICE}))).await.ok();
                }
                if let (Some(p), Some(pcm)) = (&player, crate::voice::decode(&b)) {
                    p.push(pcm);
                }
                continue;
            }
            Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
            _ => continue,
        };
        let t = v["t"].as_str().or_else(|| v["type"].as_str()).unwrap_or("");
        let g = *geom.lock().unwrap();
        let control = ctx.allow_control() && g.width > 0;
        match t {
            "ack" => {
                let mut n = inflight.lock().unwrap();
                *n = n.saturating_sub(1);
                acked.notify_one();
            }
            "ping" => { out_tx.send(text(json!({"type":"pong","ts":v["ts"]}))).await.ok(); }
            "mm" if control => {
                let (nx, ny) = (v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0));
                let (x, y) = InputHandle::to_abs(&g, nx, ny);
                input.send(Cmd::Move(x, y));
                // on the edge of the shown screen: push against it (opens a hidden dock)
                let side = |n: f64| if n >= 1.0 { 1 } else if n <= 0.0 { -1 } else { 0 };
                if cfg!(target_os = "linux") && (side(nx) != 0 || side(ny) != 0) {
                    input.send(Cmd::Push(side(nx), side(ny)));
                }
                wake.notify_one();
            }
            "mb" if control => {
                if let (Some(x), Some(y)) = (v["x"].as_f64(), v["y"].as_f64()) {
                    let (x, y) = InputHandle::to_abs(&g, x, y);
                    input.send(Cmd::Move(x, y));
                }
                input.send(Cmd::Button(v["b"].as_u64().unwrap_or(0) as u8, v["d"].as_bool().unwrap_or(false) || v["d"] == 1));
                wake.notify_one();
            }
            "wh" if control => {
                input.send(Cmd::Scroll(v["dx"].as_i64().unwrap_or(0) as i32, v["dy"].as_i64().unwrap_or(0) as i32));
                wake.notify_one();
            }
            "k" if control => {
                input.send(Cmd::Key(v["code"].as_str().unwrap_or("").into(), v["key"].as_str().unwrap_or("").into(),
                                    v["d"].as_bool().unwrap_or(false) || v["d"] == 1));
                wake.notify_one();
            }
            "combo" if control => {
                let codes: Vec<String> = v["codes"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).take(6).collect()).unwrap_or_default();
                for c in &codes { input.send(Cmd::Key(c.clone(), String::new(), true)); }
                for c in codes.iter().rev() { input.send(Cmd::Key(c.clone(), String::new(), false)); }
                wake.notify_one();
            }
            "text" if control => {
                let s: String = v["s"].as_str().unwrap_or("").chars().take(5000).collect();
                input.send(Cmd::Text(s));
                wake.notify_one();
            }
            "release" => input.send(Cmd::ReleaseAll),
            "settings" => {
                if let Some(m) = v["monitor"].as_u64() { let _ = cap.send(CapReq::Monitor(m as usize)); }
                if v.get("preset").is_some() || v.get("maxWidth").is_some() {
                    let p = v["preset"].as_str().unwrap_or("balanced").to_string();
                    let _ = cap.send(CapReq::Preset(p, v["maxWidth"].as_u64().map(|w| w as u32)));
                }
                wake.notify_one();
            }
            "full" => { let _ = cap.send(CapReq::Full); wake.notify_one(); }
            "clip_sync" => clip_sync.store(v["on"].as_bool().unwrap_or(false), Ordering::Relaxed),
            "sound" => sound_wanted.store(v["on"].as_bool().unwrap_or(false), Ordering::Relaxed),
            "mic" => {
                let mut on = v["on"].as_bool().unwrap_or(false);
                let refused = if here {
                    Some("No voice here: this is the same computer, it would echo")
                } else if !crate::voice::SUPPORTED || !ctx.cfg.read().unwrap().voice {
                    Some(NO_VOICE)
                } else {
                    None
                };
                if let (true, Some(m)) = (on, refused) {
                    on = false;
                    out_tx.send(text(json!({"type":"mic","on":false,"message":m}))).await.ok();
                }
                if on != player.is_some() {
                    player = on.then(Player::start);
                    {
                        let mut u = ctx.ui.lock().unwrap();
                        u.talking.retain(|s| *s != my_id);
                        if on {
                            u.talking.push(my_id);
                        }
                    }
                    info!("voice: {ip} turned their microphone {}", if on { "on" } else { "off" });
                    if on {
                        if let Ok(Some(why)) = tokio::task::spawn_blocking(crate::voice::speakers_silent).await {
                            let m = format!("They may not hear you: the speakers there are {why}");
                            out_tx.send(text(json!({"type":"info","message":m}))).await.ok();
                        }
                    }
                }
            }
            "clip_get" | "clip_set" if !ctx.share_clipboard() => {
                let m = "Clipboard sharing is turned off on that computer";
                out_tx.send(text(json!({"type":"info","message":m}))).await.ok();
            }
            "clip_get" => {
                let (tx, rx) = oneshot::channel();
                input.send(Cmd::ClipGet(tx));
                let m = match rx.await {
                    Ok(Ok(s)) => json!({"type":"clip","text":s.chars().take(200_000).collect::<String>()}),
                    Ok(Err(e)) => json!({"type":"info","message":format!("Clipboard: {e}")}),
                    Err(_) => json!({"type":"info","message":"Clipboard unavailable"}),
                };
                out_tx.send(text(m)).await.ok();
            }
            "clip_set" if control => {
                let s: String = v["text"].as_str().unwrap_or("").chars().take(200_000).collect();
                // the viewer has this text already: the watcher must not send it back
                *clip_known.lock().unwrap() = Some(hash_text(&s));
                let quiet = v["quiet"].as_bool().unwrap_or(false);
                let (tx, rx) = oneshot::channel();
                input.send(Cmd::ClipSet(s, tx));
                // Waiting here also keeps the order: a Ctrl+V sent right after pastes the new text.
                let m = match rx.await {
                    Ok(Ok(())) if quiet => None,
                    Ok(Ok(())) => Some("Copied to the remote clipboard".to_string()),
                    Ok(Err(e)) => Some(format!("Clipboard: {e}")),
                    Err(_) => Some("Clipboard unavailable".into()),
                };
                if let Some(m) = m {
                    out_tx.send(text(json!({"type":"info","message":m}))).await.ok();
                }
            }
            _ => {}
        }
    }

    // ---- cleanup
    streamer.abort();
    clip_watch.abort();
    sound_watch.abort();
    input.send(Cmd::ReleaseAll);
    drop(player);
    ctx.voice.leave(my_id);
    drop(cap);
    drop(out_tx);
    let _ = writer.await;
    {
        let mut u = ctx.ui.lock().unwrap();
        u.sessions.retain(|s| s.0 != my_id);
        u.talking.retain(|s| *s != my_id);
    }
    info!("viewer {ip} disconnected");
    Ok(())
}

fn hash_text(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

// --------------------------------------------- optional public tunnel ---
fn cloudflared_path() -> std::path::PathBuf {
    let name = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };
    crate::config::config_dir().join("bin").join(name)
}

fn find_or_fetch_cloudflared() -> Result<std::path::PathBuf, String> {
    let exe = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    // Apps opened from Finder get a short PATH: also look where Homebrew puts things.
    if cfg!(target_os = "macos") {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from));
    }
    for p in dirs {
        let c = p.join(exe);
        if c.is_file() {
            return Ok(c);
        }
    }
    let local = cloudflared_path();
    if local.is_file() {
        return Ok(local);
    }
    let asset = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "cloudflared-windows-amd64.exe",
        ("windows", "aarch64") => "cloudflared-windows-amd64.exe",
        ("linux", "x86_64") => "cloudflared-linux-amd64",
        ("linux", "aarch64") => "cloudflared-linux-arm64",
        ("linux", "arm") => "cloudflared-linux-arm",
        // macOS builds come as a .tgz holding a single `cloudflared` file
        ("macos", "aarch64") => "cloudflared-darwin-arm64.tgz",
        ("macos", "x86_64") => "cloudflared-darwin-amd64.tgz",
        _ => return Err("install cloudflared manually for this platform".into()),
    };
    let url = format!("https://github.com/cloudflare/cloudflared/releases/latest/download/{asset}");
    info!("downloading cloudflared from {url}");
    std::fs::create_dir_all(local.parent().unwrap()).map_err(|e| e.to_string())?;
    let resp = ureq::get(&url).call().map_err(|e| e.to_string())?;
    let part = local.with_extension("part");
    let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    std::io::copy(&mut resp.into_body().into_reader(), &mut f).map_err(|e| e.to_string())?;
    drop(f);
    if asset.ends_with(".tgz") {
        let dir = local.parent().unwrap();
        let st = std::process::Command::new("tar")
            .arg("-xzf").arg(&part).arg("-C").arg(dir).arg("cloudflared")
            .status()
            .map_err(|e| format!("unpack cloudflared: {e}"))?;
        let _ = std::fs::remove_file(&part);
        if !st.success() || !local.is_file() {
            return Err("could not unpack cloudflared".into());
        }
    } else {
        std::fs::rename(&part, &local).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&local, std::fs::Permissions::from_mode(0o755));
    }
    Ok(local)
}

static TUNNEL_PID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Changes whenever a cloudflared process starts or ends (a pending "address ready" check
/// belongs to one process only).
static TUNNEL_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A quick tunnel's address is printed before it works: until the tunnel is connected and
/// the new name is known on the internet, opening it shows a Cloudflare error page. So the
/// address is only shown once it really answers (or after a minute at most).
async fn announce_when_ready(url: String, ui: Shared, run_id: u64) {
    let probe = url.clone();
    let ready = tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .http_status_as_error(false)
            .build()
            .into();
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            if TUNNEL_GEN.load(Ordering::SeqCst) != run_id {
                return false;
            }
            // 530 / 502 = Cloudflare does not reach the tunnel yet; no answer = name not known yet
            if let Ok(r) = agent.get(&probe).call() {
                if r.status().as_u16() < 500 {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        false
    })
    .await
    .unwrap_or(false);
    if TUNNEL_GEN.load(Ordering::SeqCst) != run_id {
        return;
    }
    if !ready {
        warn!("the public address does not answer yet; it can take another minute to work");
    }
    info!("PUBLIC address: {url}");
    set_tunnel_state(&ui, "on", Some(url));
}

/// Kill the cloudflared process (internet sharing switched off, or the app closes).
pub fn stop_tunnel() {
    let pid = TUNNEL_PID.swap(0, std::sync::atomic::Ordering::SeqCst);
    if pid == 0 {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .output();
    }
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill").arg(pid.to_string()).output();
    }
}

fn set_tunnel_state(ui: &Shared, state: &str, url: Option<String>) {
    let mut u = ui.lock().unwrap();
    u.tunnel = state.to_string();
    u.public_url = url;
}

/// Internet sharing through a free Cloudflare tunnel, following the on/off switch
/// (`cfg.tunnel`) live. Off = no cloudflared process, nothing reachable from the internet.
/// Without a token it is a free "quick tunnel" (no account, random address); with a token
/// it is a free named tunnel on your own (sub)domain.
pub async fn run_tunnel(port: u16, ui: Shared, cfg: Arc<RwLock<Config>>) {
    use tokio::io::AsyncBufReadExt;
    let wanted = || cfg.read().unwrap().tunnel;
    let mut exe: Option<std::path::PathBuf> = None;
    loop {
        if !wanted() {
            set_tunnel_state(&ui, "off", None);
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        }
        set_tunnel_state(&ui, "starting", None);
        if exe.is_none() {
            match tokio::task::spawn_blocking(find_or_fetch_cloudflared).await {
                Ok(Ok(p)) => exe = Some(p),
                Ok(Err(e)) => {
                    warn!("tunnel unavailable: {e}");
                    set_tunnel_state(&ui, "error", None);
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
                Err(_) => return,
            }
        }
        let (token, fixed_url) = {
            let c = cfg.read().unwrap();
            (c.tunnel_token.clone(), c.public_url.clone())
        };
        let named = !token.is_empty();
        let mut cmd = tokio::process::Command::new(exe.as_ref().unwrap());
        if named {
            cmd.args(["tunnel", "--no-autoupdate", "run", "--token", &token]);
        } else {
            cmd.args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")]);
        }
        cmd.stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                warn!("cloudflared: {e}");
                set_tunnel_state(&ui, "error", None);
                tokio::time::sleep(Duration::from_secs(10)).await;
                continue;
            }
        };
        TUNNEL_PID.store(child.id().unwrap_or(0), std::sync::atomic::Ordering::SeqCst);
        let run_id = TUNNEL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let mut quick_url: Option<String> = None;
        let mut connected = false;
        let mut announced = false;
        info!("internet sharing: starting");
        let mut lines = child.stderr.take().map(|e| tokio::io::BufReader::new(e).lines());
        let mut check = tokio::time::interval(Duration::from_millis(300));
        let switched_off = loop {
            tokio::select! {
                line = async {
                    match lines.as_mut() {
                        Some(l) => l.next_line().await,
                        None => std::future::pending().await,
                    }
                } => {
                    let Ok(Some(line)) = line else { break false };
                    if named {
                        if line.contains("Registered tunnel connection") {
                            let url = if fixed_url.is_empty() { "your Cloudflare address".to_string() } else { fixed_url.clone() };
                            info!("PUBLIC address: {url}");
                            set_tunnel_state(&ui, "on", Some(url));
                        } else if line.contains("ERR") && line.contains("token") {
                            warn!("tunnel: {line}");
                        }
                    } else {
                        if let Some(start) = line.find("https://") {
                            let rest = &line[start..];
                            let end = rest.find(|c: char| c.is_whitespace() || c == '|').unwrap_or(rest.len());
                            let url = &rest[..end];
                            if url.ends_with(".trycloudflare.com") {
                                info!("internet sharing: got {url}, waiting until it works");
                                quick_url = Some(url.to_string());
                            }
                        }
                        if line.contains("Registered tunnel connection") {
                            connected = true;
                        }
                        if connected && !announced {
                            if let Some(url) = quick_url.clone() {
                                announced = true;
                                tokio::spawn(announce_when_ready(url, ui.clone(), run_id));
                            }
                        }
                    }
                }
                _ = check.tick() => {
                    if !wanted() { break true; }
                }
            }
        };
        if switched_off {
            info!("internet sharing: switched off");
            stop_tunnel();
            let _ = child.kill().await;
        }
        let _ = child.wait().await;
        TUNNEL_GEN.fetch_add(1, Ordering::SeqCst);
        TUNNEL_PID.store(0, std::sync::atomic::Ordering::SeqCst);
        set_tunnel_state(&ui, if switched_off { "off" } else { "starting" }, None);
        if !switched_off {
            warn!("tunnel stopped; restarting in 5 s");
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    }
}
