//! Relay server + web viewer host.
//!
//! Agents keep an outgoing control socket open (so they work behind NAT,
//! firewalls and mobile hotspots without port forwarding). When a viewer asks
//! for a device ID the relay tells that agent to open a fresh data socket and
//! then pipes bytes between the two. The relay never learns the password:
//! authentication is an HMAC challenge between viewer and agent.
use axum::{
    Router,
    extract::{
        ConnectInfo, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
use tracing::info;

use crate::web;

struct AgentEntry {
    token: String,
    name: String,
    os: String,
    tx: mpsc::UnboundedSender<String>,
    conn_id: u64,
}

#[derive(Default)]
struct Inner {
    agents: HashMap<String, AgentEntry>,
    pending: HashMap<String, (String, oneshot::Sender<WebSocket>)>,
    next_conn: u64,
}

#[derive(Clone)]
pub struct RelayState {
    inner: Arc<Mutex<Inner>>,
    agent_key: Arc<String>,
}

#[derive(Deserialize)]
struct Q {
    #[serde(default)]
    id: String,
    #[serde(default)]
    sid: String,
    #[serde(default)]
    token: String,
}

pub fn router(agent_key: String) -> Router {
    let state = RelayState { inner: Arc::default(), agent_key: Arc::new(agent_key) };
    Router::new()
        .route("/", get(|| async { asset("index.html") }))
        .route("/app/{file}", get(|axum::extract::Path(f): axum::extract::Path<String>| async move { asset(&f) }))
        .route("/api/status", get(status))
        .route("/ws/agent", get(agent_ws))
        .route("/ws/viewer", get(viewer_ws))
        .route("/ws/session", get(session_ws))
        .with_state(state)
}

fn asset(name: &str) -> Response {
    match web::get(name) {
        Some((body, mime)) => (
            [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")],
            body,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn serve(addr: SocketAddr, agent_key: String) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("relay + web viewer listening on http://{addr}");
    axum::serve(listener, router(agent_key).into_make_service_with_connect_info::<SocketAddr>()).await
}

fn digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

fn client_ip(headers: &HeaderMap, addr: SocketAddr) -> String {
    // Behind a tunnel / reverse proxy the real address is in a header.
    for h in ["cf-connecting-ip", "x-forwarded-for", "x-real-ip"] {
        if let Some(v) = headers.get(h).and_then(|v| v.to_str().ok()) {
            if let Some(first) = v.split(',').next() {
                return first.trim().to_string();
            }
        }
    }
    addr.ip().to_string()
}

async fn status(State(st): State<RelayState>, Query(q): Query<Q>) -> impl IntoResponse {
    let inner = st.inner.lock().unwrap();
    let id = digits(&q.id);
    if id.is_empty() {
        return axum::Json(json!({"ok": true, "agents_online": inner.agents.len()}));
    }
    match inner.agents.get(&id) {
        Some(a) => axum::Json(json!({"online": true, "name": a.name, "os": a.os})),
        None => axum::Json(json!({"online": false})),
    }
}

// ---------------------------------------------------------------- agents ---
async fn agent_ws(ws: WebSocketUpgrade, State(st): State<RelayState>,
                  ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    let ip = client_ip(&headers, addr);
    ws.max_message_size(1 << 20).on_upgrade(move |sock| handle_agent(sock, st, ip))
}

async fn handle_agent(sock: WebSocket, st: RelayState, ip: String) {
    let (mut sink, mut stream) = sock.split();
    let first = match tokio::time::timeout(Duration::from_secs(15), stream.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => t,
        _ => return,
    };
    let hello: serde_json::Value = match serde_json::from_str(first.as_str()) {
        Ok(v) => v,
        Err(_) => return,
    };
    let id = hello["id"].as_str().unwrap_or("").to_string();
    let token = hello["token"].as_str().unwrap_or("").to_string();
    let reject = |e: &str| Message::Text(json!({"type": "error", "error": e}).to_string().into());
    if hello["type"] != "register" || id.len() < 6 || id.len() > 12 || digits(&id) != id || token.len() < 16 {
        let _ = sink.send(reject("bad_register")).await;
        return;
    }
    if !st.agent_key.is_empty() && hello["relay_key"].as_str() != Some(st.agent_key.as_str()) {
        let _ = sink.send(reject("bad_relay_key")).await;
        return;
    }
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let conn_id = {
        let mut inner = st.inner.lock().unwrap();
        let taken = inner.agents.get(&id).map(|e| e.token != token).unwrap_or(false);
        if taken {
            None
        } else {
            inner.next_conn += 1;
            let conn_id = inner.next_conn;
            // Same agent reconnecting replaces its stale entry (old sender drops -> old task ends).
            inner.agents.insert(id.clone(), AgentEntry {
                token,
                name: hello["name"].as_str().unwrap_or("").chars().take(64).collect(),
                os: hello["os"].as_str().unwrap_or("").chars().take(32).collect(),
                tx,
                conn_id,
            });
            Some(conn_id)
        }
    };
    let Some(conn_id) = conn_id else {
        let _ = sink.send(reject("id_taken")).await;
        return;
    };
    info!("agent online  {id} from {ip}");
    let _ = sink.send(Message::Text(json!({"type": "registered", "id": id}).to_string().into())).await;

    let mut ping = tokio::time::interval(Duration::from_secs(20));
    loop {
        tokio::select! {
            out = rx.recv() => match out {
                Some(text) => if sink.send(Message::Text(text.into())).await.is_err() { break },
                None => break,
            },
            msg = stream.next() => match msg {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                _ => {}
            },
            _ = ping.tick() => if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break },
        }
    }
    let mut inner = st.inner.lock().unwrap();
    if inner.agents.get(&id).map(|a| a.conn_id) == Some(conn_id) {
        inner.agents.remove(&id);
        info!("agent offline {id}");
    }
}

// --------------------------------------------------------------- viewers ---
async fn viewer_ws(ws: WebSocketUpgrade, State(st): State<RelayState>, Query(q): Query<Q>,
                   ConnectInfo(addr): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    let ip = client_ip(&headers, addr);
    let ua: String = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("")
        .chars().take(200).collect();
    let id = digits(&q.id);
    ws.max_message_size(16 << 20).on_upgrade(move |sock| handle_viewer(sock, st, id, ip, ua))
}

async fn handle_viewer(mut viewer: WebSocket, st: RelayState, id: String, ip: String, ua: String) {
    let err = |code: &str, msg: &str| Message::Text(json!({"type":"error","error":code,"message":msg}).to_string().into());
    let sid = crate::config::random_hex(18);
    let (tx, rx) = oneshot::channel();
    let found = {
        let mut inner = st.inner.lock().unwrap();
        match inner.agents.get(&id) {
            Some(agent) => {
                let _ = agent.tx.send(json!({"type":"session","sid":sid,"ip":ip,"ua":ua}).to_string());
                inner.pending.insert(sid.clone(), (id.clone(), tx));
                true
            }
            None => false,
        }
    };
    if !found {
        let _ = viewer.send(err("offline", "That device is offline or the ID is wrong.")).await;
        return;
    }
    let agent_sock = tokio::time::timeout(Duration::from_secs(15), rx).await;
    st.inner.lock().unwrap().pending.remove(&sid);
    let Ok(Ok(agent_sock)) = agent_sock else {
        let _ = viewer.send(err("timeout", "The device did not answer.")).await;
        return;
    };
    info!("session {}: viewer {ip} <-> agent {id}", &sid[..6]);
    pipe(viewer, agent_sock).await;
    info!("session {} closed", &sid[..6]);
}

async fn session_ws(ws: WebSocketUpgrade, State(st): State<RelayState>, Query(q): Query<Q>) -> Response {
    let ok = {
        let inner = st.inner.lock().unwrap();
        match inner.pending.get(&q.sid) {
            Some((aid, _)) => inner.agents.get(aid).map(|a| a.token == q.token).unwrap_or(false),
            None => false,
        }
    };
    if !ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.max_message_size(16 << 20).on_upgrade(move |sock| async move {
        let entry = st.inner.lock().unwrap().pending.remove(&q.sid);
        if let Some((_, tx)) = entry {
            let _ = tx.send(sock);
        }
    })
}

async fn pipe(a: WebSocket, b: WebSocket) {
    let (mut a_tx, mut a_rx) = a.split();
    let (mut b_tx, mut b_rx) = b.split();
    let ab = async {
        while let Some(Ok(m)) = a_rx.next().await {
            match m {
                Message::Text(_) | Message::Binary(_) => if b_tx.send(m).await.is_err() { break },
                Message::Close(_) => break,
                _ => {}
            }
        }
        let _ = b_tx.close().await;
    };
    let ba = async {
        while let Some(Ok(m)) = b_rx.next().await {
            match m {
                Message::Text(_) | Message::Binary(_) => if a_tx.send(m).await.is_err() { break },
                Message::Close(_) => break,
                _ => {}
            }
        }
        let _ = a_tx.close().await;
    };
    tokio::select! { _ = ab => {}, _ = ba => {} }
}
