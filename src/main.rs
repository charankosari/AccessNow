// No black console window behind the app on Windows (we re-attach to the
// parent console when started from a terminal, so CLI output still works).
#![cfg_attr(all(windows, not(debug_assertions), feature = "agent"), windows_subsystem = "windows")]

mod config;
mod relay;
mod web;

#[cfg(feature = "agent")]
mod agent;
#[cfg(feature = "agent")]
mod audio;
#[cfg(feature = "agent")]
mod capture;
#[cfg(feature = "agent")]
mod gui;
#[cfg(feature = "agent")]
mod input;
#[cfg(feature = "agent")]
mod install;
#[cfg(feature = "agent")]
mod power;
#[cfg(feature = "agent")]
mod voice;
#[cfg(all(feature = "agent", target_os = "macos"))]
mod macos;
#[cfg(all(feature = "agent", target_os = "linux"))]
mod wayland;

use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use tracing::error;

#[derive(Parser)]
#[command(name = "accessnow", version, about = "Self-hosted remote desktop: see and control this computer from any browser")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Command>,

    /// Relay to connect to, e.g. https://relay.example.com (saved). Use "local" for the built-in one.
    #[arg(long)]
    relay: Option<String>,
    /// Port of the built-in relay + web viewer (saved, default 8080)
    #[arg(long)]
    port: Option<u16>,
    /// Also publish on a free public https://….trycloudflare.com address (no server needed, saved)
    #[arg(long)]
    tunnel: bool,
    /// Stop publishing on the internet (saved)
    #[arg(long)]
    no_tunnel: bool,
    /// Free Cloudflare named-tunnel token for a fixed address on your own domain (saved, implies --tunnel)
    #[arg(long)]
    tunnel_token: Option<String>,
    /// The fixed address of that tunnel, e.g. https://remote.example.com (saved)
    #[arg(long)]
    public_url: Option<String>,
    /// Let the computer sleep normally while AccessNow is open (saved)
    #[arg(long)]
    allow_sleep: bool,
    /// Keep the computer awake while AccessNow is open (saved, default)
    #[arg(long)]
    keep_awake: bool,
    /// Let the screen turn off (and lock) while nobody is connected (saved)
    #[arg(long)]
    allow_screen_off: bool,
    /// Keep the screen on and unlocked while AccessNow is open (saved, default)
    #[arg(long, conflicts_with = "allow_screen_off")]
    screen_on: bool,
    /// Shared key the relay requires from agents
    #[arg(long, env = "ACCESSNOW_RELAY_KEY", default_value = "")]
    relay_key: String,
    /// Set a permanent password (saved)
    #[arg(long)]
    password: Option<String>,
    /// Generate a new random password
    #[arg(long)]
    new_password: bool,
    /// Name shown to viewers (saved)
    #[arg(long)]
    name: Option<String>,
    /// Viewers may only watch (saved)
    #[arg(long)]
    view_only: bool,
    /// Viewers may control mouse and keyboard (saved)
    #[arg(long)]
    allow_control: bool,
    /// Viewers hear what this computer plays (saved)
    #[arg(long)]
    share_sound: bool,
    /// Viewers see the screen without sound (saved, default)
    #[arg(long)]
    no_sound: bool,
    /// No window, console only (servers, services)
    #[arg(long)]
    headless: bool,
    /// Start with the window minimized (used by autostart)
    #[arg(long)]
    minimized: bool,
    /// Print ID and password, then exit
    #[arg(long)]
    show: bool,
    /// Save the given settings, mark first-start setup as done, then exit (used by the setup wizard)
    #[arg(long, hide = true)]
    configure_only: bool,
    /// Install for this user: copy the app, add menu entry, start at login
    #[arg(long)]
    install: bool,
    /// Remove autostart and menu entry
    #[arg(long)]
    uninstall: bool,
    /// Config file path
    #[arg(long)]
    config: Option<std::path::PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Run only the relay / web-viewer server (for a VPS or always-on box)
    Relay {
        #[arg(long, env = "HOST", default_value = "0.0.0.0")]
        host: String,
        #[arg(long, env = "PORT", default_value_t = 8080)]
        port: u16,
        /// Agents must present this key to register
        #[arg(long, env = "ACCESSNOW_RELAY_KEY", default_value = "")]
        agent_key: String,
    },
}

fn main() {
    platform_init();
    tracing_subscriber::fmt()
        .with_target(false)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stdout()))
        .init();
    let cli = Cli::parse();

    if let Some(Command::Relay { host, port, agent_key }) = cli.cmd {
        let addr: SocketAddr = format!("{host}:{port}").parse().expect("bad host/port");
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        if let Err(e) = rt.block_on(relay::serve(addr, agent_key)) {
            error!("relay failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    #[cfg(feature = "agent")]
    run_agent(cli);

    #[cfg(not(feature = "agent"))]
    {
        let _ = cli;
        eprintln!("This build only contains the relay. Run: accessnow relay --port 8080");
        std::process::exit(2);
    }
}

#[cfg(feature = "agent")]
fn run_agent(cli: Cli) {
    use config::{pretty_id, random_password, Config};
    use std::sync::{Arc, Mutex, RwLock};
    use tracing::{info, warn};

    if cli.install || cli.uninstall {
        let r = if cli.install { install::install() } else { install::uninstall() };
        match r {
            Ok(m) => println!("{m}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        if !cli.install {
            return;
        }
        // run from the installed location from now on (not from Downloads / the desktop)
        if !install::running_installed_copy() {
            install::launch_installed();
            return;
        }
    }

    // ---- settings
    let mut cfg = Config::load(cli.config.clone());
    // The open copy keeps its password in memory (and saves it back), so a change made from here
    // would not take effect and would later be undone.
    if (cli.password.is_some() || cli.new_password) && std::net::TcpListener::bind("127.0.0.1:47811").is_err() {
        eprintln!("AccessNow is running: change the password in its window, or close it and try again.");
        std::process::exit(1);
    }
    if let Some(pw) = &cli.password {
        if let Err(e) = cfg.set_password(pw) {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
    if cli.new_password {
        let _ = cfg.set_password(&random_password());
    }
    if let Some(n) = &cli.name { cfg.name = n.clone(); }
    if cli.view_only { cfg.allow_control = false; }
    if cli.allow_control { cfg.allow_control = true; }
    if cli.share_sound { cfg.sound = true; }
    if cli.no_sound { cfg.sound = false; }
    if let Some(r) = &cli.relay { cfg.relay = if r == "local" { String::new() } else { r.trim_end_matches('/').to_string() }; }
    if let Some(p) = cli.port { cfg.port = p; }
    if cli.tunnel { cfg.tunnel = true; }
    if let Some(t) = &cli.tunnel_token { cfg.tunnel_token = t.trim().to_string(); cfg.tunnel = !cfg.tunnel_token.is_empty() || cfg.tunnel; }
    if let Some(u) = &cli.public_url { cfg.public_url = u.trim().trim_end_matches('/').to_string(); }
    if cli.no_tunnel { cfg.tunnel = false; }
    if cli.allow_sleep { cfg.keep_awake = false; }
    if cli.keep_awake { cfg.keep_awake = true; }
    if cli.allow_screen_off { cfg.screen_on = false; }
    if cli.screen_on { cfg.keep_awake = true; cfg.screen_on = true; }
    if cli.configure_only { cfg.setup_done = true; }
    cfg.save();
    if cli.configure_only {
        return;
    }

    if cli.show {
        println!("ID:       {}\nPassword: {}\nConfig:   {}", pretty_id(&cfg.id), cfg.password, cfg.path.display());
        return;
    }

    // ---- one copy per computer
    let _lock = match std::net::TcpListener::bind("127.0.0.1:47811") {
        Ok(l) => l,
        Err(_) => {
            eprintln!("AccessNow is already running on this computer.");
            std::process::exit(1);
        }
    };

    println!("\n  AccessNow   ID: {}   Password: {}\n", pretty_id(&cfg.id), cfg.password);
    let builtin = cfg.relay.is_empty();
    // Bind the built-in server now; if the port is taken or reserved (VPNs, Hyper-V…),
    // fall back to the next free one so the app always comes up.
    let mut std_listener = None;
    let mut port = cfg.port;
    if builtin {
        for p in (cfg.port..cfg.port.saturating_add(20)).chain([0]) {
            if let Ok(l) = std::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], p))) {
                port = l.local_addr().map(|a| a.port()).unwrap_or(p);
                if port != cfg.port {
                    warn!("port {} unavailable, using {port}", cfg.port);
                }
                let _ = l.set_nonblocking(true);
                std_listener = Some(l);
                break;
            }
        }
    }
    let relay_url = if builtin { format!("http://127.0.0.1:{port}") } else { cfg.relay.clone() };
    let cfg = Arc::new(RwLock::new(cfg));
    let ui: agent::Shared = Arc::new(Mutex::new(agent::UiState::default()));
    // macOS: ask for Screen Recording up front (adds AccessNow to the list in System Settings).
    // Accessibility is asked for by the input thread below.
    #[cfg(target_os = "macos")]
    macos::request_screen_recording();
    // Linux on Wayland: the desktop asks once for screen sharing + remote control
    // (remembered on GNOME 46+ / Plasma 6). On X11 nothing needs to be allowed.
    #[cfg(target_os = "linux")]
    if wayland::active() {
        wayland::start();
    }
    let input = input::spawn();
    let ctx = agent::Ctx::new(cfg.clone(), input, ui.clone(), relay_url, cli.relay_key.clone());

    let rt = tokio::runtime::Runtime::new().expect("runtime");
    {
        let (ctx, ui, relay_key, tcfg) = (ctx.clone(), ui.clone(), cli.relay_key.clone(), cfg.clone());
        rt.spawn(async move {
            if builtin {
                let listener = match std_listener
                    .ok_or_else(|| std::io::Error::other("no free port"))
                    .and_then(tokio::net::TcpListener::from_std)
                {
                    Ok(l) => l,
                    Err(e) => {
                        error!("cannot listen on port {port}: {e}");
                        let mut u = ui.lock().unwrap();
                        u.status = "error".into();
                        u.detail = format!("port {port} is busy – start with --port <other>");
                        return;
                    }
                };
                let app = relay::router(relay_key).into_make_service_with_connect_info::<SocketAddr>();
                tokio::spawn(async move {
                    let _ = axum::serve(listener, app).await;
                });
                let lan = lan_urls(port);
                info!("viewer on this network: {}", lan.join("  "));
                ui.lock().unwrap().lan = lan;
                // follows the "Share on the internet" switch live (idle while it is off)
                tokio::spawn(agent::run_tunnel(port, ui.clone(), tcfg));
            }
            agent::run(ctx).await;
        });
    }

    // keep the computer awake while the app is open (and the screen on, see `screen_on`)
    power::spawn_keep_awake(cfg.clone(), ui.clone());

    if !cli.headless && has_display() {
        if let Err(e) = gui::run(cfg, ui, ctx.kill.clone(), ctx.voice.clone(), cli.minimized) {
            error!("window failed ({e}); continuing in console mode");
            rt.block_on(async {
                let _ = tokio::signal::ctrl_c().await;
            });
        }
    } else {
        rt.block_on(async {
            let _ = tokio::signal::ctrl_c().await;
        });
    }
    // Window closed / Ctrl+C: stop everything. Viewers are disconnected, the tunnel process is killed,
    // and nothing keeps streaming in the background.
    info!("AccessNow is closing – sharing stopped");
    let _ = ctx.kill.send("AccessNow was closed on that computer.");
    agent::stop_tunnel();
    rt.shutdown_timeout(std::time::Duration::from_secs(2));
    std::process::exit(0);
}

#[cfg(feature = "agent")]
fn lan_urls(port: u16) -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(list) = local_ip_address::list_afinet_netifas() {
        for (_, ip) in list {
            if let std::net::IpAddr::V4(v4) = ip {
                if !v4.is_loopback() && !v4.is_link_local() {
                    v.push(format!("http://{v4}:{port}"));
                }
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

#[cfg(feature = "agent")]
fn has_display() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    } else {
        true
    }
}

#[cfg(windows)]
fn platform_init() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    unsafe {
        // Physical pixels everywhere so capture and cursor coordinates agree.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn platform_init() {}
